#[cfg(test)]
const _: &str = include_str!("../ratchets/browser_commands.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_link_input.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/navigate_input.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/navigate_attachment.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_href.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_link_ink.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/fragment_href.toml");
use super::*;
use std::process::Command;

#[test]
fn seeded_static_pages_share_the_live_url_reader() {
    let source = r#"routes nav:
  home "/" render=build
  item "/item/:id" render=build pages=range(16).map(n => `p${n}`)
component App:
  view:
    column:
"#;
    let row = r#"      text top(nav).url padding=12 font-size=15 border-radius=8 opacity=(top(nav).fragment == "dim" ? 0.5 : 1)
"#;
    let (_temp, mut request) = regressions_tests::fixture(&format!("{source}{}", row.repeat(4)));
    request.development = false;
    let site = prepare(&request).unwrap();
    let sessions: Vec<_> = site
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("assets/session."))
        .collect();
    assert_eq!(sessions.len(), 1);
    let (path, script) = sessions[0];
    let script = std::str::from_utf8(script).unwrap();
    assert!(script.contains("\"p15\"") && script.contains("padding:12px"));
    for n in 0..16 {
        let file = format!("item/p{n}/index.html");
        let html = std::str::from_utf8(&site.files[&file]).unwrap();
        assert_eq!(html.matches(&format!(">/item/p{n}<")).count(), 4);
        assert_eq!(html.matches("padding:12px").count(), 4, "{html}");
        assert!(!html.contains("class="), "{html}");
        assert!(html.contains(&format!(r#"src="/{path}""#)));
        assert!(!html.contains("\"p15\""));
    }
}

#[test]
fn seeded_client_shell_names_the_script_after_css_expansion() {
    let source = r##"routes nav:
  home "/"
    item "/items/:id"
component App:
  state items = ["A", "B", "C", "D"]
  action add:
    items = items.concat(["E"])
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for it in items key=it:
        column backgroundMaterial=(items.length > 4 ? "glass" : "none"):
          text it padding=12 color="#1c1917" font-size=15
      button "Add" press=add
"##;
    let (_temp, mut request) = regressions_tests::fixture(source);
    request.development = false;
    std::fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let site = prepare(&request).unwrap();
    let (path, script) = site
        .files
        .iter()
        .find(|(name, _)| name.starts_with("assets/session."))
        .unwrap();
    let digest = format!("{:x}", Sha256::digest(script));
    assert_eq!(path, &format!("assets/session.{}.js", &digest[..12]));
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains(&format!(r#"src="/{path}""#)));
    assert!(html.contains("[data-exact-material=glass]"));
}

/// Two labels run one action, whose body then stands in a function of its own.
#[test]
fn seeded_label_presses_share_an_action_on_a_page_with_a_route_condition() {
    let source = r#"routes nav:
  tab home "/"
  tab other "/other"
component App:
  state n = 0
  state on = false
  state log = ""
  action add:
    n = n + 1
    log = log + "add,"
  action flip(value: bool):
    on = value
  view:
    column:
      if top(nav).name == "home":
        text "Home"
      label role="button" press=add:
        text "One"
        input type="checkbox" checked=on change=flip
      label role="button" press=add:
        text "Two"
        input type="checkbox" checked=on change=flip
      text log
"#;
    let (_temp, mut request) = regressions_tests::fixture(source);
    request.development = false;
    let site = prepare(&request).unwrap_or_else(|error| panic!("{error:?}"));
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    // The click that the browser sends on is dropped before it opens a turn.
    let guard = "e=>{e.stopPropagation();{const l=e.target.closest('label')";
    assert_eq!(html.matches(guard).count(), 2, "{html}");
}

/// The document of a live reader or an editor carries a policy, also when it has no inline
/// script. A shell keeps early presses at any size, because it is painted before its file arrives.
#[test]
fn seeded_client_shell_with_live_markdown_names_its_script_under_its_policy() {
    let lines: String = (0usize..600)
        .map(|n| {
            let text = crate::chunk_api::digest(&n.to_le_bytes());
            format!("      text \"{text}\"\n")
        })
        .collect();
    let reader = r#"
type Reply = { text: string }
source answer() -> Reply:
  url "https://feed.example/answer"
component App:
  state n = 0
  state asked = false
  resource reply = answer() when asked as shape Reply else empty()
  action ask:
    asked = true
  action add:
    n = n + 1
  view:
    column:
      button `Add ${n}` press=add
      button "Ask" press=ask
      text reply.text markup="markdown"
"#;
    let editor = r#"
component App:
  state n = 0
  state draft = ""
  action add:
    n = n + 1
  action edit(v: string):
    draft = v
  view:
    column:
      button `Add ${n}` press=add
      textarea value=draft input=edit markup="markdown" aria-label="Draft"
"#;
    for (app, lines) in [(reader, lines.as_str()), (editor, "")] {
        let source = format!("routes nav:\n  home \"/\"\n    item \"/items/:id\"\n{app}{lines}");
        let (_temp, mut request) = regressions_tests::fixture(&source);
        request.development = false;
        std::fs::write(
            request.app.join("app.json"),
            r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_live_markdown":true,"web_routes":{"client_shell":true}}"#,
        )
        .unwrap();
        let site = prepare(&request).unwrap();
        let session = |(name, _): &(&String, _)| name.starts_with("assets/session.");
        let (path, script) = site.files.iter().find(session).unwrap();
        let integrity = crate::chunk_api::inline_digest(script);
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains(&format!(
            r#"<script src="/{path}" integrity="sha256-{integrity}"></script>"#
        )));
        assert!(html.contains("const q=r._log=[];"));
        let script = std::str::from_utf8(script).unwrap();
        assert!(script.contains("function drain("));
        let policies = site.reader_policies.unwrap().0;
        let policy = policies["index.html"].as_str().expect("a policy");
        assert!(policy.starts_with("script-src 'self' "), "{policy}");
        let inline = html.matches("<script").count() - 1;
        assert_eq!(policy.matches("'sha256-").count(), inline);
        assert_eq!(inline, 1);
        assert!(!policy.contains(&integrity));
    }
}

/// A button that shares an answer or refreshes it writes no state and opens no route.
#[test]
fn a_page_with_an_answer_and_no_state_runs_its_buttons() {
    let source = include_str!("../tests/request-adoption/stateless.contract");
    let nested = source
        .replace("  shop \"/\" render=build", "  shop \"/\" render=build:")
        .replace("  product \"/products", "    product \"/products");
    let client = source.replace("render=request", "render=client");
    let built = source
        .replace("/products/:id\" render=request", "/products\" render=build")
        .replace("top(nav).params.id", "\"7\"");
    let polled = source.replace(
        "  view:",
        "  task poll mount:\n    every(1000, again)\n  view:",
    );
    for source in [source, &nested, &client, &built, &polled] {
        for development in [false, true] {
            let (_temp, mut request) = crate::regressions_tests::fixture(source);
            request.development = development;
            let result = build(&request);
            assert_eq!(result.exit_code, 0, "{source}\n{:?}", result.findings);
        }
    }
}

#[test]
fn request_routes_preserve_the_full_session_from_entry() {
    let scalar = include_str!("../tests/routes/history-commits-scalar.contract");
    let item = "    item \"/items/:id\"\n";
    assert_eq!(scalar.matches(item).count(), 1);
    let button_only = scalar.replace(item, "    item \"/items/:id\" render=request\n");
    let linked = include_str!("../tests/routes/cold-detail-router.contract");
    let depth = linked.replace("stack(nav).length", "depth(nav)");
    for source in [&*button_only, linked, &depth] {
        let (_temp, mut request) = super::regressions_tests::fixture(source);
        request.development = false;
        let default = build(&request);
        request.out = request.out.with_file_name("full");
        let full = build_with_cold_entries(&request, ColdEntries::Full);
        assert_eq!(full.exit_code, 0, "{:?}", full.findings);
        assert_eq!(default.exit_code, 0, "{:?}", default.findings);
        assert!(default.result["regions"].is_null());
        let hashes = |publication: Envelope| {
            publication
                .artifacts
                .into_iter()
                .map(|file| file.revision)
                .collect::<Vec<_>>()
        };
        assert_eq!(hashes(default), hashes(full));
    }
}

#[test]
fn request_routes_without_history_operations_keep_the_deferred_entry() {
    let source = include_str!("../tests/routes/cold-visit.contract");
    let (_temp, mut request) = super::regressions_tests::fixture(source);
    request.development = false;
    let publication = build(&request);
    assert_eq!(publication.exit_code, 0, "{:?}", publication.findings);
    assert!(publication.result["regions"]["continuation"].is_string());
}

#[test]
fn routed_publication_selects_path_binding_and_focus_landing() {
    let app = r#"component App
  state count = 0
  action next
    count = count + 1
  view
    column
      button press=next
        text `${count}`
"#;
    for development in [false, true] {
        for (routes, path_bound, inherits) in [
            ("", false, false),
            ("    item \"/items/:id\"\n", true, false),
            (
                "    item \"/items/:id\"\n      detail \"/items/:id/detail\"\n",
                true,
                true,
            ),
        ] {
            let source = format!("routes nav\n  home \"/\"\n{routes}{app}");
            let (_temp, mut request) = super::regressions_tests::fixture(&source);
            request.development = development;
            let result = build(&request);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
            for (helper, selected) in [
                ("function routeParams(", path_bound),
                ("const urlEncode=", path_bound),
                ("function routeAncestor(", inherits),
                ("function routeArrive(", true),
                ("replace cannot change the root route", development),
            ] {
                assert_eq!(html.contains(helper), selected, "{routes:?} {helper}");
            }
        }
    }
}
#[test]
#[ignore = "Chrome process startup is qualified hourly"]
fn route_shell_builds_one_document_per_pattern() {
    let source="routes nav\n  home \"/\" render=build\n    item \"/items/:id\"\n  entry \"/entries/:id\"\n  notfound render=build\ncomponent App\n  view\n    column\n      text top(nav).url role=\"heading\" aria-level=3 testId=\"url\"\n      text searchParam(top(nav), \"q\") testId=\"query\"\n      text `${depth(nav)}` testId=\"depth\"\n      text fragment(top(nav)) testId=\"fragment\"\n      if fragment(top(nav)) == \"heading\"\n        text \"Fragment heading\" role=\"heading\" aria-level=4 testId=\"conditional-heading\"\n      if top(nav).name == \"notfound\"\n        text \"Missing\" testId=\"missing\"\n";
    let (_temp, mut request) = super::regressions_tests::fixture(source);
    request.development = false;
    let manifest = request.app.join("app.json");
    let original = std::fs::read(&manifest).unwrap();
    let mut exact_host: serde_json::Value = serde_json::from_slice(&original).unwrap();
    exact_host["web_host"] = json!("exact-path");
    std::fs::write(&manifest, serde_json::to_vec(&exact_host).unwrap()).unwrap();
    let refused = build(&request);
    assert_eq!(refused.exit_code, 1);
    assert!(refused.findings[0]
        .message
        .contains("Route /items/:id needs a pattern-capable host"));
    assert!(!request.out.exists());
    std::fs::write(&manifest, &original).unwrap();
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    println!("URL shell bytes: {}", result.result["files"]);
    assert!(request.out.join("routes/1.html").exists());
    let table = std::fs::read_to_string(request.out.join("routes.json")).unwrap();
    assert!(table.contains("/items/:id"));
    let compare = |site: &std::path::Path| {
        Command::new("bun")
            .args(["test", "web/tests/routes/browser.test.mjs"])
            .args(["--test-name-pattern", "routes shell"])
            .env("EXACT_ROUTES_SHELL", site)
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
            .output()
            .unwrap()
    };
    let control = compare(&request.out);
    let diagnostic = |result: &std::process::Output| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        )
    };
    assert!(control.status.success(), "{}", diagnostic(&control));
    println!("{}", diagnostic(&control));
    for (seed, from, to) in [
        (
            "form-query",
            "urlDecode(v)",
            "urlDecode(v.replaceAll('+','%20'))",
        ),
        (
            "stale-fragment",
            "nav[5]=location.hash.slice(1);patch(r,view());",
            "patch(r,view());",
        ),
        ("heading-element", "tag:'h4'", "tag:'div'"),
        ("depth", "String(visitCount)", "String(1)"),
    ] {
        let mutant = request.out.with_file_name(seed);
        let mut prepared = prepare(&request).unwrap();
        let mut changed = false;
        for (name, bytes) in &mut prepared.files {
            if name.ends_with(".html") {
                let original = String::from_utf8(bytes.clone()).unwrap();
                let seeded = original.replace(from, to);
                changed |= seeded != original;
                *bytes = seeded.into_bytes();
            }
        }
        assert!(changed);
        output::publish(&mutant, prepared.files).unwrap();
        let result = compare(&mutant);
        assert!(
            !result.status.success(),
            "{seed} must fail the same Chrome comparison"
        );
        assert!(
            diagnostic(&result).contains("AssertionError"),
            "{}",
            diagnostic(&result)
        );
        println!("emitted URL seed refused by Chrome: {seed}");
    }
}

#[test]
fn parallel_route_projection_is_byte_identical_to_sequential() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(compare_projection)
        .unwrap()
        .join()
        .unwrap()
}

fn compare_projection() {
    let mut items = String::new();
    for i in 1..=24 {
        items.push_str(&format!(
            "    Item(slug=\"item-{i}\", title=\"Item {i}\", body=\"Parallel route projection parity check item {i}.\"),\n"
        ));
    }
    let source = format!(
        r##"type Item = {{ slug: string, title: string, body: string }}
fn allItems() -> Item[] = [
{items}]
routes nav
  home "/" render=build
  item "/items/:slug" render=build pages=allItems().map(i => i.slug)
  notfound render=build
component App
  state q = ""
  state tab = "a"
  derive items = allItems()
  derive cur = top(nav)
  derive active = cur.name == "item" ? first(items.filter(i => i.slug == cur.params.slug)) : none
  action follow(u: string)
    nav = go(nav, u)
  action editQ(v: string)
    q = v
  action pick(t: string)
    tab = t
  view
    column navigationKey=`${{cur.id}}` navigate=follow padding=16 background-color="#ffffff"
      header padding=12 background-color="#f8fafc"
        link href=path("home")
          text "Home"
        input type="text" value=q input=editQ aria-label="Search" padding=8
      if cur.name == "home"
        column gap=8 padding=12
          h1 "Catalog"
          for it in items key=it.slug
            link href=path("item", it.slug) padding=8
              text it.title
      elif cur.name == "item":
        match active
          case some(it)
            column gap=8 padding=12 background-color="#f5f5f4" border-radius=8
              head title=it.title description=it.body
              h1 it.title
              text it.body
              row role="tablist" gap=8
                button role="tab" press=pick("a") padding=8
                  text "A"
                button role="tab" press=pick("b") padding=8
                  text "B"
              button "Pick" appearance="none" disabled=(tab == "a")
                :disabled
                  opacity=0.5
              text (tab == "a" ? it.title : it.body)
          case none
            text "Missing"
      else
        text "404"
"##
    );
    let (_temp, mut request) = super::regressions_tests::fixture(&source);
    for development in [false, true] {
        request.development = development;

        let build = |threads| {
            let mut census = census::Census::default();
            std::rc::Rc::get_mut(&mut census.publication_work)
                .unwrap()
                .available_threads = Some(8);
            census.jobs.limit = std::num::NonZeroUsize::new(threads);
            let publication = prepare_recorded(&request, &mut census).unwrap();
            assert!(census.route_cases.len() >= 25);
            let work = &census.publication_work;
            assert_eq!(
                work.native_route_invariants.get(),
                usize::from(!development)
            );
            let workers = work.projection_threads.borrow();
            assert!(!workers.contains(&std::thread::current().id()));
            assert_eq!(workers.len(), if threads == 1 { 0 } else { threads });
            publication
        };
        let par = build(4);
        let seq = build(1);
        assert_eq!(par.files, seq.files, "development: {development}");
        assert_eq!(par.statuses, seq.statuses);
        assert_eq!(par.closure, seq.closure);
        assert_eq!(par.static_route_reasons, seq.static_route_reasons);
        assert_eq!(par.long_list_hints, seq.long_list_hints);
    }
}

#[cfg(debug_assertions)]
fn project_on_four_threads(view: &str) -> (Prepared, std::sync::Arc<census::RouterWork>) {
    use std::fmt::Write as _;
    let mut source = String::from("routes nav\n  home \"/\" render=build\n");
    for n in 1..16 {
        writeln!(source, "  r{n} \"/r{n}\" render=build").unwrap();
    }
    source.push_str(view);
    let (_temp, mut request) = super::regressions_tests::fixture(&source);
    request.development = false;
    let mut census = census::Census::default();
    let work = std::sync::Arc::new(census::RouterWork::default());
    let counters = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    counters.available_threads = Some(4);
    counters.routing = Some(work.clone());
    let prepared = prepare_recorded(&request, &mut census).unwrap();
    assert!(prepared.files.len() >= 16, "{:?}", prepared.files.keys());
    let threads = census.publication_work.projection_threads.borrow().len();
    assert_eq!(threads, 4);
    (prepared, work)
}

#[test]
#[cfg(debug_assertions)]
fn route_projection_threads_share_one_index_and_routing_table() {
    let (_, work) = project_on_four_threads(
        r#"component App
  view
    column
      text top(nav).name
      link href=path("home")
        text "Home"
"#,
    );
    let (metadata, table_checks, launches) = work.counts();
    assert_eq!(launches, 16);
    let indexes = work.indexes.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!((indexes, metadata, table_checks), (1, 1, 1));
}

#[test]
#[cfg(debug_assertions)]
fn route_projection_threads_share_constant_guards() {
    let (prepared, work) = project_on_four_threads(
        r#"component App
  view
    column
      if top(nav).name == "home"
        if true
          row role="tablist"
            button "A" role="tab"
            button "B" role="tab"
      link href=path("home")
        text "Home"
"#,
    );
    assert_eq!(
        work.guard_scans.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    let helpers: Vec<_> = prepared
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".html"))
        .filter(|(_, bytes)| std::str::from_utf8(bytes).unwrap().contains("ArrowRight"))
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(helpers, ["index.html"]);
}

/// A document of a shared publication carries its own route's rules, so the last route's
/// template brings the rules that the other documents lack.
#[test]
fn seeded_shared_route_template_brings_its_rules() {
    let mut source = String::from("routes nav:\n  home \"/\" render=request\n");
    for n in 1..=9 {
        source += &format!("  s{n} \"/s{n}/:id\" render=request\n");
    }
    source += r##"component App:
  derive page = top(nav).name
  state on = false
  state height = 30
  action toggle:
    on = !on
  action edit(next: number):
    height = next
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      if page == "s9":
        button "Toggle" press=toggle backgroundMaterial=(on ? "glass" : "none")
        if on:
          input type="range" value=height input=edit aria-label="Height":
            ::slider-fill
              background-color="#112233"
"##;
    for n in 1..=8 {
        source += &format!("      if page == \"s{n}\":\n        link \"Last\" href=\"/s9/x\"\n");
    }
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = crate::prepare_recorded(&request, &mut crate::census::Census::default()).unwrap();
    let has = |file: &str, part: &str| {
        let text = std::str::from_utf8(&site.files[file]).unwrap();
        text.contains(part)
    };
    assert!(has(
        "routes/9.html",
        "document.currentScript.remove();</script>"
    ));
    let guarded = |file: &String| has(file, "if(!r._rangePaint){");
    assert!(site.files.keys().any(guarded), "one painter for a page");
    for part in [
        ":where([data-exact-material=glass])",
        "--exact-slider-fill:#112233",
        "._rangePaint = paint",
    ] {
        assert!(
            !has("routes/2.html", part) && has("routes/9.html", part),
            "{part}"
        );
        let mut files = site.files.keys();
        let brings = |file: &String| file.starts_with("regions/") && has(file, part);
        assert!(files.any(brings), "{part}");
    }
}

/// A document that loads its navigation code later carries its own rules and leaves those of
/// other routes to their files.
#[test]
fn a_document_leaves_the_rules_of_other_routes_to_their_files() {
    let paragraphs = "        text \"A paragraph long enough for a file.\"\n".repeat(45);
    let source = format!(
        r##"routes nav
  home "/"
  second "/second"
component App
  derive page = top(nav).name
  state on = false
  state height = 30
  action flip
    on = !on
  action edit(next: number)
    height = next
  action follow(url: string)
    nav = go(nav, url)
  view
    column navigationKey=`${{top(nav).id}}` navigate=follow
      if page == "home"
        link "Second" href="/second"
{paragraphs}      if page == "second"
        button "Show" press=flip
        if on
          input type="range" value=height input=edit aria-label="Height"
            ::slider-fill
              background-color="#112233"
{paragraphs}"##
    );
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = crate::prepare_recorded(&request, &mut crate::census::Census::default()).unwrap();
    for part in ["--exact-slider-fill:#112233", "._rangePaint = paint"] {
        let carries = |(name, bytes): (&String, &Vec<u8>)| {
            std::str::from_utf8(bytes)
                .is_ok_and(|text| text.contains(part))
                .then(|| name.split('/').next().unwrap().to_owned())
        };
        let files: Vec<_> = site.files.iter().filter_map(carries).collect();
        assert_eq!(files, ["regions", "second"], "{part}");
    }
}

/// Every name in the table keeps its own filter and tints, and a state that nothing writes
/// leaves only the branch it selects.
#[test]
fn seeded_materials_publish_their_table_rows() {
    let publish_on = |element: &str, material: &str| {
        let source = format!(
            "component App:\n  state fixed = false\n  state on = false\n  action flip:\n    on = !on\n  view:\n    column:\n      {element} backgroundMaterial={material}:\n        text \"A\"\n"
        );
        let (_temp, mut request) = regressions_tests::fixture(&source);
        request.development = false;
        let site =
            crate::prepare_recorded(&request, &mut crate::census::Census::default()).unwrap();
        String::from_utf8(site.files["index.html"].clone()).unwrap()
    };
    let publish = |material: &str| publish_on("column", material);
    let glass = publish("\"glass\"");
    assert!(glass.contains("light-dark(#ffffffb3,#262629b3)"));
    let tinted = |name: &&&str| **name != "progressive-blur";
    for name in exact_kernel_style::generated::MATERIALS
        .iter()
        .filter(tinted)
    {
        let row = exact_kernel_style::generated::material(name).unwrap();
        let html = publish(&format!("\"{name}\""));
        assert!(html.contains(&format!(
            "[data-exact-material={name}]{{--exact-tint:light-dark("
        )));
        assert!(html.contains(&format!("blur({}px) saturate({}%)", row.blur, row.saturate)));
        assert!(html.contains(&format!(r#"data-exact-material="{name}""#)));
        assert!(!html.contains("<script"));
        // Reduced transparency and forced colors leave the opaque page color.
        assert!(html.contains(&format!(
            "@media (prefers-reduced-transparency:reduce),(forced-colors:active){{:where([data-exact-material={name}]){{background-color:Canvas}}[data-exact-material={name}]{{--exact-tint:Canvas!important;backdrop-filter:none!important}}}}"
        )));
    }
    for unpainted in ["\"none\"", "(fixed ? \"glass\" : \"none\")"] {
        let html = publish(unpainted);
        assert!(!html.contains("material") && !html.contains("<script"));
        // A button that cannot paint keeps the plain reset.
        assert!(!publish_on("button press=flip", unpainted).contains("--exact-tint"));
    }
    assert_eq!(publish("(fixed ? \"none\" : \"glass\")"), glass);
}

#[test]
fn progressive_blur_radius_needs_the_material_on_its_box() {
    for other in ["", r#" backgroundMaterial="glass""#] {
        let source = format!("component App:\n  view:\n    row{other} progressiveBlurRadius=24\n");
        let (_temp, request) = regressions_tests::fixture(&source);
        let findings = crate::check_source(&request.app.join("app.contract"), &source);
        let diagnostic = findings
            .iter()
            .find(|d| d.message.contains("progressive-blur"))
            .expect("missing material");
        let at = diagnostic.range.as_ref().unwrap();
        assert_eq!(&source[at.start..at.end], "progressiveBlurRadius");
    }
}

/// The blur of a `progressive-blur` box fades out in a layer under the box's content, at the
/// authored radius or the table's.
#[test]
fn seeded_progressive_blur_fades_in_its_own_layer() {
    let publish = |view: &str| {
        let source = format!(
            "component App:\n  state on = false\n  state many = 0\n  action flip:\n    on = !on\n    many = many + 1\n  view:\n    column:\n      button \"Flip\" press=flip\n      {view}\n"
        );
        let (_temp, mut request) = regressions_tests::fixture(&source);
        request.development = false;
        crate::prepare_recorded(&request, &mut crate::census::Census::default())
            .map(|site| String::from_utf8(site.files["index.html"].clone()).unwrap())
    };
    let blur = r#"backgroundMaterial="progressive-blur""#;
    let html = publish(&format!("row {blur}")).unwrap();
    let marked = "[data-exact-material=progressive-blur]";
    assert!(html.contains(&format!(":where({marked}){{position:relative;isolation:isolate;--exact-blur:16px}}{marked}{{backdrop-filter:none!important}}")));
    assert!(html.contains(
        "backdrop-filter:blur(var(--exact-blur));mask-image:linear-gradient(#000,#0000 calc(100% - .5px))"
    ));
    assert!(html.contains(&format!("{marked}::after{{display:none}}")));
    assert!(!html.contains("data-exact-blur"));
    for (radius, shown) in [("24", "24"), ("0", "0"), ("-4", "0"), ("250", "100")] {
        let html = publish(&format!("row {blur} progressiveBlurRadius={radius}")).unwrap();
        assert!(
            html.contains(&format!(r#"data-exact-blur="{shown}""#)),
            "{radius}"
        );
        assert!(html.contains(&format!(
            r#"[data-exact-blur="{shown}"]{{--exact-blur:{shown}px}}"#
        )));
    }
    let html = publish(&format!("row {blur} progressiveBlurRadius=(on ? 24 : 0)")).unwrap();
    for shown in ["24", "0"] {
        assert!(html.contains(&format!(
            r#"[data-exact-blur="{shown}"]{{--exact-blur:{shown}px}}"#
        )));
    }
    assert!(publish(
        r#"row backgroundMaterial=(on ? "progressive-blur" : "none") progressiveBlurRadius=24"#
    )
    .is_ok());
    // Neither a radius without end nor an element without a layer can be published.
    assert!(publish(&format!("row {blur} progressiveBlurRadius=many")).is_err());
    for (element, name) in [
        ("input value=\"A\" aria-label=\"A\"", "input"),
        ("scroll height=80", "scroll"),
        ("scroll height=80 scroll-restoration=\"manual\"", "scroll"),
        ("column height=80 overflow-y=\"auto\"", "scroll"),
    ] {
        let refused = format!("{:?}", publish(&format!("{element} {blur}")).unwrap_err());
        let expected = format!("a {name} cannot show progressive-blur; put it on a box around it");
        assert!(refused.contains(&expected), "{refused}");
    }
    publish(&format!("column overflow=\"hidden\" {blur}")).unwrap();
}

/// A static page holds the state rules of its own controls. Controls whose rules are the same
/// share them, and the declarations of one state share a block.
#[test]
fn static_documents_carry_only_their_rendered_control_paint() {
    let source = include_str!("../tests/routes/static-control-paint.contract");
    let (_temp, mut request) = regressions_tests::fixture(source);
    request.development = false;
    let site = prepare(&request).unwrap();
    let page = |path: &str| std::str::from_utf8(&site.files[path]).unwrap();
    assert!(!page("index.html").contains(":hover{"));
    let links = page("links/index.html");
    let markers: Vec<_> = links
        .split(" data-exact-control-")
        .skip(1)
        .map(|tail| tail.split_once([' ', '>']).unwrap().0)
        .collect();
    assert_eq!(markers.len(), 3);
    assert_eq!(markers[0], markers[1]);
    assert_ne!(markers[0], markers[2]);
    for marker in markers {
        assert!(links.contains(&format!("[data-exact-control-{marker}]")));
    }
    let rules: Vec<_> = links
        .split(":hover{")
        .skip(1)
        .map(|rest| rest.split_once('}').unwrap().0)
        .collect();
    assert_eq!(rules.len(), 2, "{links}");
    let card = rules.iter().find(|css| css.contains("#eeeeee")).unwrap();
    for side in ["top", "right", "bottom", "left"] {
        assert!(card.contains(&format!("border-{side}-color:")), "{card}");
    }
    assert!(rules.iter().any(|css| css.contains("#ddeeff")), "{links}");
}

/// A script can show a control that the document does not hold yet, in another arm or on the route
/// that a link opens. Its rules have to be on the page already.
#[test]
fn scripted_documents_carry_the_paint_of_controls_shown_later() {
    let source = include_str!("../tests/routes/static-control-paint.contract")
        .replace(" activate=never", "")
        .replace(
            "  view:\n    column:\n",
            "  state open = false\n  action show:\n    open = true\n  view:\n    column:\n      button \"Show\" press=show\n      if open:\n        link href=\"/links\" class=Card:\n          text \"All links\"\n",
        );
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert_eq!(html.matches(":hover{").count(), 2, "{html}");
    // The hidden card and both linked cards use one selector. The notice has its own.
    assert_eq!(html.matches("[data-exact-control-").count(), 2, "{html}");
}

/// Buttons that the script creates later print the numbers that the page's rules name. Two that look
/// alike share one, but a button that gives a child a look keeps its own, or its child would lose it.
#[test]
fn scripted_controls_share_a_number_unless_a_child_names_them() {
    let mut source = String::from(
        "component App:\n  state open = false\n  action show:\n    open = !open\n  view:\n    column:\n      button \"Show\" press=show\n      if open:\n",
    );
    for child in ["            #name:\n              color=\"#ff0000\"\n", ""] {
        for name in ["One", "Two"] {
            source.push_str(&format!(
                "        button press=show appearance=\"none\":\n          :hover:\n            background-color=\"#eeeeee\"\n{child}          text \"{name}\" id=\"name\"\n"
            ));
        }
    }
    for colour in ["#ff0000", "#ff0000", "#ffff00"] {
        source.push_str(&format!(
            "        button press=show appearance=\"none\":\n          :active:\n            background-color=(open ? \"{colour}\" : \"#000000\")\n          text \"Paint\"\n"
        ));
    }
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let buttons: Vec<_> = html
        .split("type:\"button\",")
        .filter_map(|rest| rest.split_once("'data-exact-control-").map(|(_, id)| id))
        .map(|rest| rest.split_once('\'').unwrap().0)
        .collect();
    let [first, second, plain, same, red, also_red, yellow] = buttons[..] else {
        panic!("{buttons:?}: {html}");
    };
    assert_ne!(first, second);
    assert_eq!(plain, same);
    assert_eq!(red, also_red);
    assert_ne!(red, yellow);
    assert_eq!(html.matches("[data-exact-press-").count(), 4);
    for number in buttons {
        assert!(html.contains(&format!("[data-exact-control-{number}]")));
    }
}

#[test]
fn seeded_read_only_window_link_needs_no_command_queue() {
    let compiled = contract::compile(
        r#"routes nav:
  home "/" render=build
component App:
  view:
    link "Home" href="/" window="new"
"#,
    )
    .unwrap();
    let plan = plan::Plan::new(&compiled);
    // Keep an openWindow command in the selection even though this script has no handlers.
    plan.facts.commands.get_or_init(|| {
        let mut selection = crate::commands::Selection::default();
        selection.open_window = true;
        selection
    });
    let mut page = projection::Page::default();
    routes::script(&plan, &mut page, &mut census::Census::default()).unwrap();
    assert!(page.activation.contains("function routeOpenWindow("));
    assert!(!page.activation.contains("browserCommands"));
}

/// A release rewrites each caller of `label`. Its threads find the calls as one thread does.
#[test]
fn threads_share_a_function_whose_callers_a_release_rewrites() {
    let routes: String = (1..16)
        .map(|n| format!("  r{n} \"/r{n}\" render=build\n"))
        .collect();
    let source = format!(
        r#"fn label(name: string, n: number) -> string =
  n > 10 ? `${{name}} has more than ten items in the list` : `${{name}} has ${{n.toFixed(2)}} items in the list`
routes nav:
  home "/" render=build
{routes}component App:
  state n = 0
  derive size = "tiny"
  action more:
    n = n + 1
  view:
    main:
      button "More" press=more
      text label("north", n) + size
      text label("south", n + 1) + size
      text label("east", n * 2) + size
"#
    );
    let (_temp, mut request) = super::regressions_tests::fixture(&source);
    request.development = false;
    let page = |threads| {
        let mut census = census::Census::default();
        let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
        work.available_threads = Some(threads);
        let mut site = prepare_recorded(&request, &mut census).unwrap();
        String::from_utf8(site.files.remove("index.html").unwrap().to_vec()).unwrap()
    };
    let one = page(1);
    assert_eq!(one.matches("more than ten").count(), 1, "{one}");
    assert_eq!(page(4), one);
}

#[test]
fn a_lone_retained_row_gets_its_arm_frame_without_an_extra_call() {
    // Eight routes let a page load its views in modules, where every branch has a function.
    let routes: String = (1..8)
        .map(|i| format!("  tab other{i} \"/other/{i}\"\n"))
        .collect();
    let source = format!("routes nav:\n  tab home \"/\"\n{routes}")
        + r#"component App:
  state visible = true
  action flip:
    visible = !visible
  view:
    main:
      button "Toggle" press=flip
      for name, i in ["A", "B"] key=name:
        if visible:
          text `${name} ${i}`
"#;
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = prepare(&request).unwrap();
    assert!(site.files.iter().any(|(name, bytes)| {
        name.starts_with("regions/")
            && std::str::from_utf8(bytes)
                .is_ok_and(|script| script.contains("(s0?[kept('n3',k,[items],j"))
    }));
}

#[test]
fn closed_roles_and_materials_follow_their_own_state() {
    use crate::component_factories::component_dom;
    let source = r#"enum Material = "regular" | "thin" | "none"
enum Role = "group" | "region"
component App:
  state surface: Material = "regular"
  state kind: Role = "group"
  action change:
    surface = "thin"
    kind = "region"
  view:
    column:
      button "Change" press=change
      view role=kind aria-label="Board" backgroundMaterial=surface
"#;
    let html = crate::expr_tests::build(source).unwrap();
    for name in ["regular", "thin"] {
        assert!(html.contains(&format!("[data-exact-material={name}]")));
    }
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
function check(role, material) {
    const box = root.firstElementChild.children[1];
    if (box.getAttribute('role') !== role ||
        box.getAttribute('data-exact-material') !== material) throw Error(walk(root));
}
check('group', 'regular');
buttons(root)[0].onclick(ev());
check('region', 'thin');
"#,
    );
}

#[test]
fn select_omits_its_implicit_role_when_an_enum_returns_to_it() {
    use crate::component_factories::component_dom;

    let html = crate::expr_tests::build(
        r#"enum Role = "combobox" | "menu"
component App:
  state kind: Role = "menu"
  action change:
    kind = "combobox"
  view:
    column:
      button "Change" press=change
      select role=kind aria-label="Pick" value="a":
        option "A" value="a"
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
const role = () => root.firstElementChild.children[1].getAttribute('role');
if (role() !== 'menu') throw Error(walk(root));
buttons(root)[0].onclick(ev());
if (role() !== null) throw Error(walk(root));
"#,
    );
}

#[test]
fn a_symbol_inside_either_enum_control_role_stays_decorative() {
    let html = crate::expr_tests::build(
        r#"enum Role = "button" | "link"
component App:
  state kind: Role = "button"
  action change:
    kind = "link"
  view:
    row role=kind aria-label="Add" press=change:
      image "symbol:add"
"#,
    )
    .unwrap();
    let (_, svg) = html.split_once("<svg ").unwrap();
    assert!(svg
        .split_once('>')
        .unwrap()
        .0
        .contains(r#"aria-hidden="true""#));
}

#[test]
fn progressive_blur_requires_a_material_enum_that_can_select_it() {
    let source = r#"enum Material = "regular" | "thin"
type Panel = { surface: Material }
component App:
  state panel: Panel = Panel(surface="regular")
  action change:
    panel = Panel(surface="thin")
  view:
    column:
      button "Change" press=change
      row backgroundMaterial=panel.surface progressiveBlurRadius=24
"#;
    let publish = crate::expr_tests::build;
    assert!(publish(source)
        .unwrap_err()
        .contains("progressiveBlurRadius"));
    let html = publish(&source.replace("thin", "progressive-blur")).unwrap();
    assert!(html.contains("[data-exact-material=progressive-blur]"));
}

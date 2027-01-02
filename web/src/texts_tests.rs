const _: &str = include_str!("../ratchets/texts.toml");
use std::fs;

fn install_tables(app: &std::path::Path) {
    let fixture = crate::expr_tests::repository().join("apps/web-fixture/texts/strings");
    let strings = app.join("strings");
    fs::create_dir(&strings).unwrap();
    for file in ["en.json", "de.json", "de-AT.json"] {
        fs::copy(fixture.join(file), strings.join(file)).unwrap();
    }
}

fn publish(request: &crate::Build) -> String {
    let result = crate::build(request);
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
    fs::read_to_string(request.out.join("index.html")).unwrap()
}

#[test]
fn unused_tables_leave_the_page_byte_identical() {
    let (_temp, mut request) =
        crate::regressions_tests::fixture("component App:\n  view:\n    text \"Hello\"\n");
    request.development = true;
    let plain = publish(&request);
    request.out = request.out.with_file_name("preview");
    let result = crate::DevSession::default().build_observed(&request).0;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert!(!request.out.join("exact-texts").exists());
    assert!(plain == fs::read_to_string(request.out.join("index.html")).unwrap());
    request.development = false;
    request.out = request.out.with_file_name("release");
    let plain = publish(&request);
    install_tables(&request.app);
    request.out = request.out.with_file_name("with-tables");
    assert_eq!(plain, publish(&request));
    assert!(!request.out.join("exact-texts").exists());
}

#[test]
fn an_embedded_module_can_exclude_a_language_button() {
    let source = r#"component App:
  view:
    Card(shown=false)
component Card(shown: bool):
  action choose:
    setLocale("de")
  view:
    column:
      if shown:
        button "Deutsch" press=choose
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    install_tables(&request.app);
    let result = crate::build_embed(&request, &Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
}

#[test]
fn only_a_live_standalone_document_can_save_a_language() {
    let source = r#"routes nav:
  home "/" render=build
component App:
  action choose:
    setLocale("de")
  view:
    button "Deutsch" press=choose
"#;
    check_standalone_modes(source, "setLocale needs a live standalone document");
}

fn check_standalone_modes(source: &str, refusal: &str) {
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    install_tables(&request.app);
    let embedded = crate::build_embed(&request, &Default::default());
    request.fragment = Some("guest".into());
    request.out = request.out.with_file_name("fragment");
    let fragment = crate::build(&request);
    request.fragment = None;
    request.out = request.out.with_file_name("snapshot");
    fs::write(
        request.app.join("app.json"),
        r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"},"web":{"url_states":["/"],"snapshots":{}}}"#,
    )
    .unwrap();
    for result in [embedded, fragment, crate::build(&request)] {
        assert!(
            result.findings.iter().any(|f| f.message.contains(refusal)),
            "{:?}",
            result.findings
        );
    }
}

#[test]
fn localized_text_byte_row_and_separate_translation_assets() {
    let app = crate::expr_tests::repository().join("apps/web-fixture/texts");
    let source = fs::read_to_string(app.join("app.contract")).unwrap();
    for route in ["", crate::expr_tests::days::BUILD_ROUTE] {
        let source = format!("{route}{source}");
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        install_tables(&request.app);
        let html = publish(&request);
        assert!(html.contains(">1 items<") && html.contains(">Add<"));
        if route.is_empty() {
            let failures = crate::expr_tests::bytes("texts", &html);
            assert!(failures.is_empty(), "{}", failures.join("\n"));
        }
        assert!(!html.contains("Dinge") && !html.contains("Sachen"));
        assert!(!html.contains("localStorage") && !html.contains("sessionStorage"));
        assert!(!html.contains("setLocale"));
        let asset =
            |locale| fs::read_to_string(request.out.join(format!("exact-texts/{locale}.json")));
        assert_eq!(
            asset("de").unwrap(),
            r#"{"add":"Mehr","count":"{n} Dinge"}"#
        );
        assert_eq!(asset("de-AT").unwrap(), r#"{"count":"{n} Sachen"}"#);
        assert!(asset("en").is_err());
    }
}

/// A page with translations asks for the reader's language as it opens, so even a long page
/// starts without waiting for input.
#[test]
fn a_long_page_with_translations_starts_as_it_opens() {
    let app = crate::expr_tests::repository().join("apps/web-fixture/texts");
    let source = fs::read_to_string(app.join("app.contract")).unwrap();
    let rows: String = (0..320)
        .map(|i| {
            format!(
                "      if count > {i}:\n        text `Row {i} of a long page, now ${{count}}`\n"
            )
        })
        .collect();
    let source = format!("{}{source}{rows}", crate::expr_tests::days::BUILD_ROUTE);
    for (translated, waits) in [(false, true), (true, false)] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        install_tables(&request.app);
        if !translated {
            for file in ["de.json", "de-AT.json"] {
                fs::remove_file(request.app.join("strings").join(file)).unwrap();
            }
        }
        assert_eq!(publish(&request).contains("function _boot("), waits);
    }
}

#[test]
fn the_document_states_the_base_tables_language() {
    let source = "component App:\n  view:\n    text t(\"hi\")\n";
    for (manifest, base, html, missing) in [
        ("", "en", r#"<html lang="en">"#, r#"<html lang="en">"#),
        (
            r#""strings":{"base":"ur"},"#,
            "ur",
            r#"<html lang="ur" dir="rtl">"#,
            r#"<html lang="en">"#,
        ),
        (
            r#""lang":"ur-PK","strings":{"base":"ur"},"#,
            "ur",
            r#"<html lang="ur-PK" dir="rtl">"#,
            r#"<html lang="ur-PK">"#,
        ),
        (
            r#""lang":"en-GB","#,
            "en",
            r#"<html lang="en-GB">"#,
            r#"<html lang="en-GB">"#,
        ),
    ] {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        let manifest =
            format!(r#"{{"name":"Test",{manifest}"app":{{"id":"dev.exact.test","name":"Test"}}}}"#);
        fs::write(request.app.join("app.json"), manifest).unwrap();
        fs::create_dir(request.app.join("strings")).unwrap();
        fs::write(
            request.app.join(format!("strings/{base}.json")),
            r#"{"hi":"Hi"}"#,
        )
        .unwrap();
        let page = publish(&request);
        assert!(page.contains(html), "{html}: {page}");
        let page = fs::read_to_string(request.out.join("404.html")).unwrap();
        assert!(page.contains(missing), "{missing}: {page}");
    }
}

/// A document that shows a translated text or a month loads the reader's language, also if it has
/// only links.
/// A page that gives the same component a fixed text has no script.
#[test]
fn a_translated_page_asks_for_the_readers_language() {
    let source = r#"routes nav:
  home "/" render=MODE
  about "/about" render=MODE
component App:
  state message = ""
  action say:
    message = t("add")
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      if top(nav).name == "home":
        SHOWN
        link "About" href="/about"
      if top(nav).name == "about":
        Badge(label="About")
        Labels(items=["About"])
component Badge(label: string):
  view:
    text label
component Labels(items: string[]):
  view:
    column:
      for item in items key=item:
        text item
"#;
    let press = "text message\n        button \"Say\" press=say";
    for shown in [
        r#"text t("add")"#,
        r#"Badge(label=t("add"))"#,
        r#"Labels(items=[t("add")])"#,
        r#"text formatDate("2026-12-24", 0, "month")"#,
        press,
    ] {
        for mode in ["request", "build"] {
            let source = source.replace("SHOWN", shown).replace("MODE", mode);
            let (_temp, mut request) = crate::regressions_tests::fixture(&source);
            request.development = false;
            install_tables(&request.app);
            let site = crate::prepare(&request).unwrap();
            let page = |file: &str| std::str::from_utf8(&site.files[file]).unwrap();
            let home = page("index.html");
            assert!(home.contains("fetch('/exact-texts/'"), "{mode} {shown}");
            let about = page("about/index.html").replace(crate::native_route::RELOAD, "");
            assert!(!about.contains("<script"), "{mode} {shown}");
        }
    }
}

/// A detail page shows the list of a split beside it, and the list can take a translated text.
#[test]
fn a_detail_page_asks_for_the_language_of_its_list() {
    let source = r#"routes nav:
  tab home "/" render=build:
    first "/first" render=build
  notfound render=build
component App:
  view:
    main navigationKey=`${top(nav).id}` position="relative":
      if top(nav).name == "notfound":
        text "Missing"
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          column navigationKey=`${visit.id}` navigationSplit=280 position="absolute" inset=0:
            header:
              text "List" role="heading"
            Badge(label=LABEL)
        if visit.name == "first":
          column navigationKey=`${visit.id}` position="absolute" inset=0:
            header:
              text "Detail" role="heading"
            Badge(label="Fixed")
component Badge(label: string):
  view:
    text label
"#;
    for (label, asks) in [(r#"t("add")"#, true), (r#""Add""#, false)] {
        let source = source.replace("LABEL", label);
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        install_tables(&request.app);
        let site = crate::prepare(&request).unwrap();
        let detail = std::str::from_utf8(&site.files["first/index.html"]).unwrap();
        assert_eq!(detail.contains("fetch('/exact-texts/'"), asks, "{label}");
    }
}

/// More languages add names to the list that the page chooses from. Their texts and formats stay
/// in a file for each language, whatever document opens and wherever its script is.
#[test]
fn the_first_load_has_nothing_of_an_inactive_language() {
    let source = r#"routes nav:
  home "/" render=build
  second "/second" render=build
component App:
  state count = 1
  action more:
    count = count + 1
  view:
    column navigationKey=`${top(nav).id}`:
      if top(nav).name == "home":
        text t("add")
        text formatDate("2026-12-24", 0, "month")
        text formatNumber(count, "compact")
        button "More" press=more
        link "Second" href="/second"
      else:
        text relativeTime(count * 60000)
        button "More" press=more
"#;
    // A text, a month, a compact number and a relative time.
    let marks = |tag: &str| match tag {
        "de" => ["SENTINEL-de", "Dezember", "Mio", "Minute"],
        "ja" => ["SENTINEL-ja", "12月", "万", "分後"],
        "ar" => ["SENTINEL-ar", "ديسمبر", "مليون", "دقيقة"],
        _ => ["SENTINEL-ru", "декабрь", "млн", "минуту"],
    };
    let mut sizes = Vec::new();
    for tags in [&["de"][..], &["de", "ja", "ar", "ru"]] {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        let strings = request.app.join("strings");
        fs::create_dir(&strings).unwrap();
        fs::write(strings.join("en.json"), r#"{"add":"Add"}"#).unwrap();
        for tag in tags {
            let table = format!(r#"{{"add":"SENTINEL-{tag}"}}"#);
            fs::write(strings.join(format!("{tag}.json")), table).unwrap();
        }
        let site = crate::prepare(&request).unwrap();
        let text = |file: &str| std::str::from_utf8(&site.files[file]).unwrap();
        for tag in tags {
            let own = text(&format!("exact-texts/{tag}.json"));
            for mark in marks(tag) {
                assert!(own.contains(mark), "{tag} {mark}: {own}");
                for (file, bytes) in &site.files {
                    let table = file.starts_with("exact-texts/");
                    let shown = !table && String::from_utf8_lossy(bytes).contains(mark);
                    assert!(!shown, "{file} has {mark}");
                }
            }
        }
        sizes.push(["index.html", "second/index.html"].map(|file| text(file).len()));
    }
    // Each tag is in the choice of the language, and a right-to-left one in that of the direction.
    for (few, many) in std::iter::zip(sizes[0], sizes[1]) {
        assert!(
            many - few < 60,
            "{few} bytes with 2 languages, {many} with 5"
        );
    }
}

const LEGAL: &str = r#"routes nav:
  home "/" render=build HomePage
  legal "/:tag/terms" render=build lang=tag pages=["en", "de", "ar", "de-AT", "zz"] LegalPage
  notfound render=build

component App:
  view:
    column:
      outlet

component HomePage:
  view:
    text "Home"

component LegalPage(tag: string):
  view:
    column:
      h1 t("title")
      text formatDate("2026-12-24", 0, "month")
      link "Deutsch" href=path("legal", "de")
"#;
#[test]
fn built_pages_read_the_language_in_the_path() {
    let source = LEGAL.replace(
        "      text formatDate",
        "      text formatNumber(1234.5, \"decimal\")\n      text formatDate",
    );
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    let strings = request.app.join("strings");
    fs::create_dir(&strings).unwrap();
    for (tag, title) in [("en", "Terms"), ("de", "Bedingungen"), ("ar", "الشروط")] {
        fs::write(
            strings.join(format!("{tag}.json")),
            format!(r#"{{"title":"{title}"}}"#),
        )
        .unwrap();
    }
    publish(&request);
    assert!(!request.out.join("exact-texts").exists());
    for (path, lang, title, month) in [
        ("de", "de", "Bedingungen", "Dezember"),
        ("de-AT", "de", "Bedingungen", "Dezember"),
        ("ar", "ar", "الشروط", "ديسمبر"),
        ("en", "en", "Terms", "December"),
        ("zz", "en", "Terms", "December"),
    ] {
        let html =
            fs::read_to_string(request.out.join(format!("{path}/terms/index.html"))).unwrap();
        assert!(
            html.contains(title) && html.contains(month),
            "{path}: {html}"
        );
        let number = if lang == "de" { "1.234,5" } else { "1,234.5" };
        assert!(html.contains(number), "{path}: {html}");
        assert_eq!(html.contains("Terms"), lang == "en");
        assert!(!html.contains("<script"), "{path}: {html}");
        assert!(html.contains(&format!("lang=\"{lang}\"")));
        assert_eq!(html.contains("dir=\"rtl\""), lang == "ar");
    }
    request.development = true;
    request.out = request.out.with_file_name("development");
    publish(&request);
    let german = fs::read_to_string(request.out.join("de/terms/index.html")).unwrap();
    assert!(german.contains("Bedingungen") && !german.contains("December"));

    let path = request.app.join("app.contract");
    for target in ["ios", "android", "macos", "linux", "windows", "tvos"] {
        let errors = contract::CompileSession::new()
            .check_target(&path, Some(target), &mut Default::default())
            .err()
            .expect("native target accepted lang=");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("Use `lang=` on web only")),
            "{target}: {errors:?}"
        );
    }
    for bad in [
        source.replace("home \"/\" render=build", "home \"/\" render=request"),
        source.replace("home \"/\" render=build", "home \"/\" render=cached"),
        source
            .replace(
                "component HomePage:",
                "component HomePage:\n  resource local = exactTime()",
            )
            .replace(r#"text "Home""#, "text local.timeZone"),
        source
            .replace(
                "component HomePage:",
                r#"component HomePage:
  state n = 0
  action tick:
    n = n + 1
  task beat when true:
    every(100, tick)"#,
            )
            .replace(r#"text "Home""#, "text `${n}`"),
        source.replace("lang=tag", "lang=other"),
        source.replace("lang=tag", "lang=tag lang=tag"),
        source
            .replace("text \"Home\"", "button \"Home\" press=change")
            .replace(
                "component HomePage:",
                "component HomePage:\n  action change:\n    setLocale(\"de\")",
            ),
    ] {
        fs::write(&path, bad).unwrap();
        let errors = contract::CompileSession::new()
            .check_target(&path, Some("web"), &mut Default::default())
            .err()
            .expect("invalid lang= accepted");
        assert!(
            errors.iter().any(|e| e.message.contains("lang")),
            "{errors:?}"
        );
    }
}

#[test]
fn language_pages_with_one_table() {
    let source = LEGAL.replace(r#"      text formatDate("2026-12-24", 0, "month")"#, "");
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    fs::create_dir(request.app.join("strings")).unwrap();
    fs::write(request.app.join("strings/en.json"), r#"{"title":"Terms"}"#).unwrap();
    fs::write(
        request.app.join("app.json"),
        r#"{"name":"Test","lang":"fr","app":{"id":"dev.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    publish(&request);
    let html = fs::read_to_string(request.out.join("de/terms/index.html")).unwrap();
    assert!(
        html.contains("Terms") && html.contains("lang=\"en\"") && !html.contains("<script"),
        "{html}"
    );
}

#[test]
fn language_pages_open_as_documents_from_translated_siblings() {
    let source = LEGAL
        .replace(
            "  notfound",
            r#"  about "/:slug/about" render=build pages=["de"] AboutPage
  notfound"#,
        )
        .replace(
            r#"    text "Home""#,
            r#"    column:
      text t("title")
      link "Deutsch" href=path("legal", "de")

component AboutPage(slug: string):
  view:
    text t("title")"#,
        );
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    fs::create_dir(request.app.join("strings")).unwrap();
    for (tag, title) in [("en", "Terms"), ("de", "Bedingungen")] {
        fs::write(
            request.app.join(format!("strings/{tag}.json")),
            format!(r#"{{"title":"{title}"}}"#),
        )
        .unwrap();
    }
    let home = publish(&request);
    let about = fs::read_to_string(request.out.join("de/about/index.html")).unwrap();
    let legal = fs::read_to_string(request.out.join("de/terms/index.html")).unwrap();
    assert!(
        home.contains("/de/terms") && !home.contains("<script") && !legal.contains("<script"),
        "home script {}, legal script {}",
        home.contains("<script"),
        legal.contains("<script")
    );
    assert!(about.contains("Terms") && about.contains("lang=\"en\"") && !about.contains("<script"));
    // Enough sites for a live development build to share the inspector across pages.
    request.development = true;
    request.out = request.out.with_file_name("dev");
    let labels = "      text \"Label\"\n".repeat(350);
    fs::write(
        request.app.join("app.contract"),
        source.replace("      text t", &format!("{labels}      text t")),
    )
    .unwrap();
    publish(&request);
    let german = fs::read_to_string(request.out.join("de/terms/index.html")).unwrap();
    assert!(!german.contains("<script"));
}

#[test]
fn language_pages_require_a_static_list_and_catalog() {
    let source = LEGAL.replace("h1 t(\"title\")", "h1 \"Title\"");
    let no_pages = source.replace("pages=[\"en\", \"de\", \"ar\", \"de-AT\", \"zz\"] ", "");
    assert!(contract::compile(&no_pages)
        .err()
        .is_some_and(|e| e.message.contains("pages=")));
    let request_page = source.replace("render=build lang", "render=request lang");
    let cached = source.replace("render=build lang", "render=cached lang");
    let (_temp, request) = crate::regressions_tests::fixture(&source);
    let path = request.app.join("app.contract");
    for bad in [&request_page, &cached, &source] {
        assert!(contract::compile(bad)
            .err()
            .is_some_and(|e| e.message.contains("lang")));
        fs::write(&path, bad).unwrap();
        let errors = contract::CompileSession::new()
            .check_target(&path, None, &mut Default::default())
            .err()
            .unwrap();
        assert!(
            errors.iter().any(|e| e.message.contains("lang")),
            "{errors:?}"
        );
    }
    fs::create_dir(request.app.join("strings")).unwrap();
    fs::write(request.app.join("strings/en.json"), r#"{"title":"Terms"}"#).unwrap();
    fs::write(&path, LEGAL).unwrap();
    fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let errors = contract::CompileSession::new()
        .check_target(&path, Some("web"), &mut Default::default())
        .err()
        .unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("client_shell") && e.message.contains("lang")),
        "{errors:?}"
    );
}

#[test]
fn language_pages_evaluate_assertions_and_page_lists_in_the_base_language() {
    let source = LEGAL
        .replace("pages=[\"en\"", "pages=[t(\"code\")")
        + "\nassert t(\"title\") == \"Terms\"\nassert formatNumber(1234.5, \"decimal\") == \"1,234.5\"\n";
    let (_temp, request) = crate::regressions_tests::fixture(&source);
    let strings = request.app.join("strings");
    fs::create_dir(&strings).unwrap();
    fs::write(strings.join("en.json"), r#"{"code":"en","title":"Terms"}"#).unwrap();
    fs::write(
        strings.join("de.json"),
        r#"{"code":"de","title":"Bedingungen"}"#,
    )
    .unwrap();
    publish(&request);
    assert!(request.out.join("en/terms/index.html").exists());
}

const STACK: &str = r#"routes nav:
  home "/" render=build
  legal "/:tag/terms" render=build lang=tag pages=["en", "de"]
  notfound render=build
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text t("add")
"#;

#[test]
fn language_pages_need_a_built_fallback_for_a_navigation_stack() {
    let (_temp, request) = crate::regressions_tests::fixture(STACK);
    install_tables(&request.app);
    publish(&request);
    let path = request.app.join("app.contract");
    for line in ["", "  notfound\n"] {
        fs::write(&path, STACK.replace("  notfound render=build\n", line)).unwrap();
        let errors = contract::CompileSession::new()
            .check_target(&path, Some("web"), &mut Default::default())
            .err()
            .expect("accepted a client fallback");
        assert!(
            errors.iter().any(|e| e.message.contains("notfound render=build") && e.message.contains("lang=")),
            "{errors:?}"
        );
    }
}

#[test]
fn watch_entry_refuses_a_path_language() {
    let (_temp, request) = crate::regressions_tests::fixture(STACK);
    install_tables(&request.app);
    let entry = contract::WatchEntry {
        source: "watch.contract".into(),
        component: "App".into(),
        independent: true,
        sync: vec![],
        watch_state: vec![],
        secrets: Vec::new(),
    };
    fs::write(request.app.join(&entry.source), STACK).unwrap();
    let errors = contract::compile_watch(&request.app, &entry)
        .err()
        .expect("watch accepted lang=");
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("Use `lang=` on web only")),
        "{errors:?}"
    );
}

#[test]
fn language_pages_need_standalone_documents() {
    check_standalone_modes(STACK, "`lang=` needs standalone documents");
}

#[test]
fn translation_edit_matches_a_full_dev_publication() {
    let (_temp, mut request) = crate::regressions_tests::fixture(include_str!(
        "../../apps/web-fixture/texts/app.contract"
    ));
    request.development = true;
    let tags = [
        "en", "de", "fr", "es", "it", "pt", "ru", "ja", "ko", "nl", "da", "sv", "pl", "el", "tr",
        "fi",
    ];
    let strings = request.app.canonicalize().unwrap().join("strings");
    fs::create_dir(&strings).unwrap();
    let save = |tag: &str, word: &str| {
        let mut table = serde_json::json!({"count":format!("{{n}} {tag}"),"add":word});
        for i in 0..998 {
            table[format!("label{i}")] = format!("{tag} label {i}").into();
        }
        fs::write(
            strings.join(format!("{tag}.json")),
            serde_json::to_vec(&table).unwrap(),
        )
        .unwrap();
    };
    for tag in tags {
        save(tag, tag);
    }
    let mut session = crate::DevSession::default();
    for i in 0..6 {
        save("ru", &format!("More {i}"));
        let old = request.out.clone();
        request.out = old.with_file_name(format!("site{i}"));
        let start = std::time::Instant::now();
        let fast = session.publish_translation(&old, &request.out, &strings.join("ru.json"));
        assert_eq!(fast.is_some(), i != 0);
        if fast.is_none() {
            let result = session.build_observed(&request).0;
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        }
        eprintln!("save {i} {:?}", start.elapsed());
        assert_eq!(session.publication_work(), (1, 1));
        compare_fresh(&mut request);
    }
}

fn compare_fresh(request: &mut crate::Build) {
    let edited = request.out.clone();
    request.out = edited.with_extension("fresh");
    let result = crate::DevSession::default().build_observed(request).0;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    fn files(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut all = std::collections::BTreeMap::new();
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            if entry.path().is_dir() {
                for (name, bytes) in files(&entry.path()) {
                    all.insert(
                        std::path::PathBuf::from(entry.file_name()).join(name),
                        bytes,
                    );
                }
            } else {
                all.insert(entry.file_name().into(), fs::read(entry.path()).unwrap());
            }
        }
        all
    }
    let actual = files(&edited);
    let expected = files(&request.out);
    assert!(actual.keys().eq(expected.keys()));
    for (name, bytes) in expected {
        assert!(actual[&name] == bytes, "{} differs", name.display());
    }
    request.out = edited;
}

#[test]
fn translation_edit_requires_the_same_plural_choice_and_arguments() {
    let message = ".input {$n :number} .match $n one {{One row}} * {{{n} rows}}";
    let reworded = message.replace("row", "result");
    assert_eq!(
        contract_lower::message_edits("rows", "en", message, &reworded).unwrap(),
        [
            ("rows\u{1f}one".into(), "One row", "One result"),
            ("rows".into(), "{n} rows", "{n} results"),
        ]
    );
    for edited in [
        message.replace("one", "2"),
        message.replace("{n}", "{name}"),
        message.replace(".input {$n :number} ", ""),
        message.replace("$n", "$count"),
        message.replace("*", ""),
    ] {
        assert!(
            contract_lower::message_edits("rows", "en", message, &edited).is_none(),
            "{edited}"
        );
    }
}

#[test]
fn translation_edit_rechecks_publisher_inputs() {
    let source = include_str!("../../apps/web-fixture/texts/app.contract").replace(
        "column:",
        r##"column accent-color="light-dark(#224466, #6688aa)":"##,
    );
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    install_tables(&request.app);
    let path = request.app.canonicalize().unwrap().join("strings/de.json");
    let original = fs::read_to_string(&path).unwrap();
    let mut session = crate::DevSession::default();
    let result = session.build_observed(&request).0;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    for (i, word) in ["symbol:star", "AccentColor", "smooth", "assets/star.png"]
        .into_iter()
        .flat_map(|word| [word, "Weiter"])
        .enumerate()
    {
        fs::write(&path, original.replace("Mehr", word)).unwrap();
        let old = request.out.clone();
        request.out = old.with_file_name(format!("edit{i}"));
        assert!(
            session
                .publish_translation(&old, &request.out, &path)
                .is_none(),
            "{word}"
        );
        let result = session.build_observed(&request).0;
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        compare_fresh(&mut request);
    }
}

#[test]
fn translation_edit_rebuilds_a_bundle_reading_the_table() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        r#"component App:
  resource hello = greet("Ada") as shape string else empty()
  view:
    column:
      text hello
      text t("add")
"#,
    );
    install_tables(&request.app);
    fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"org.exact.fixture.edit","name":"Edit"},"modules":["app-sources"]}"#,
    )
    .unwrap();
    fs::write(
        request.app.join("app.ts"),
        r#"import words from "./strings/de.json"
export async function greet(name: string) { return words.add + name }
"#,
    )
    .unwrap();
    rebuild_after_word_edit(&mut request);
}

fn rebuild_after_word_edit(request: &mut crate::Build) {
    let path = request.app.canonicalize().unwrap().join("strings/de.json");
    let mut session = crate::DevSession::default();
    let result = session.build_observed(request).0;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    fs::write(
        &path,
        fs::read_to_string(&path).unwrap().replace("Mehr", "Weiter"),
    )
    .unwrap();
    let old = request.out.clone();
    request.out = old.with_file_name("edited");
    assert!(session
        .publish_translation(&old, &request.out, &path)
        .is_none());
    let result = session.build_observed(request).0;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    compare_fresh(request);
}

#[test]
fn translation_edit_leaves_retained_rows_to_reload() {
    let leaves = r#"component App:
  state quantity = "1"
  action edit(value: string):
    quantity = value
  view:
    column:
      text t("add")
      for tag in ["en", "de"] key=tag:
        column:
          text tag
          input value=quantity input=edit aria-label=tag
          text quantity
"#;
    let list = r#"component App:
  resource clock = exactTime()
  view:
    column:
      text clock.resolvedLocale
      for tag in ["en", "de"] key=tag:
        column:
          text tag
          text t("add")
"#;
    for (source, store) in [(list, "viewportRegions"), (leaves, "leafNodes")] {
        let (_temp, request) = crate::regressions_tests::fixture(source);
        install_tables(&request.app);
        let html = publish(&request);
        assert!(html.contains(store), "{store}");
        assert!(!html.contains("refreshTexts"), "{store}");
    }
}

#[test]
fn translation_edit_does_not_restart_the_clock() {
    let (_temp, request) = crate::regressions_tests::fixture(
        r#"component App:
  state enabled = false
  resource clock = exactTime() when enabled
  action open:
    enabled = true
  view:
    column:
      button "Enable" press=open
      text clock.resolvedLocale
      text t("add")
"#,
    );
    install_tables(&request.app);
    let html = publish(&request);
    let refresh = html
        .split_once("function refreshTexts")
        .unwrap()
        .1
        .split_once("catch")
        .unwrap()
        .0;
    assert!(!refresh.contains("platformSample"), "{refresh}");
}

#[test]
fn translation_edit_rebuilds_language_documents() {
    let (_temp, mut request) = crate::regressions_tests::fixture(&LEGAL.replace("title", "add"));
    install_tables(&request.app);
    rebuild_after_word_edit(&mut request);
    assert!(fs::read_to_string(request.out.join("de/terms/index.html"))
        .unwrap()
        .contains("Weiter"));
}

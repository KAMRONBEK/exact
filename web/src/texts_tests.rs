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
    request.development = false;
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
            result.findings.iter().any(|f| f
                .message
                .contains("setLocale needs a live standalone document")),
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
        assert!(!html.contains("localStorage") && !html.contains("setLocale"));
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

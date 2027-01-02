use super::*;
use crate::regressions_tests::fixture;

#[test]
fn only_completely_static_groups_consume_duplicates() {
    let body = "margin-top:1px;margin-right:2px;margin-bottom:3px;margin-left:2px;\
                    margin-top:3px;row-gap:1px;column-gap:2px;row-gap:2px;";
    let folded = normalize_css("display:flex;", body, &BTreeSet::new());
    assert!(folded.starts_with("display:flex;"));
    assert!(folded.contains("margin:3px 2px;"));
    assert!(folded.contains("gap:2px;"));
    assert!(!folded.contains("margin-") && !folded.contains("-gap"));
    let kept = normalize_css(
        "",
        body,
        &BTreeSet::from([StyleId::MarginLeft, StyleId::RowGap]),
    );
    assert!(kept.contains("margin-top:1px;margin-top:3px;"));
    assert!(kept.contains("row-gap:1px;row-gap:2px;"));

    let border = "border-top-width:1px;border-right-width:2px;\
                  border-bottom-width:3px;border-left-width:4px;";
    assert_eq!(
        normalize_css("", border, &BTreeSet::new()),
        "border-width:1px 2px 3px 4px;"
    );
    assert_eq!(
        normalize_css("", border, &BTreeSet::from([StyleId::BorderWidthBottom])),
        border
    );

    let corners = "border-top-left-radius:1px;border-top-right-radius:1px;\
                       border-bottom-right-radius:1px;border-bottom-left-radius:1px/2px;";
    let kept = normalize_css("", corners, &BTreeSet::new());
    assert!(kept.contains("border-bottom-left-radius:1px/2px;"));
    assert!(!kept.contains("border-radius:"));
}

#[test]
fn seeded_css_placeholders_in_text_preserve_classes_and_content() {
    let publish = |key: &str| {
        let source = format!(
            "component App:\n  view:\n    column:\n      text \"{key}\"\n{}",
            "      text \"Card\" padding=12 font-size=16 color=\"#1c1917\"\n".repeat(8)
        );
        let (_temp, mut request) = fixture(&source);
        request.development = false;
        let mut site = crate::prepare(&request).unwrap();
        String::from_utf8(site.files.remove("index.html").unwrap()).unwrap()
    };
    let plain = publish("key|value");
    assert_eq!(plain.matches("class=\"e0\"").count(), 8);
    let key = "key\x1dS\x1d\x1dH0\x1d\u{e000}value";
    assert_eq!(publish(key), plain.replace("key|value", key));
    let all = format!("{key}{}", Sheet::MARKS);
    let inline = publish(&all);
    assert!(inline.contains(&all));
    assert_eq!(inline.matches("padding:12px;").count(), 8);
}

#[test]
fn seeded_css_placeholders_in_an_app_module_survive_publication() {
    let (_temp, mut request) = fixture(
        "component App:\n  resource label = read() as shape string\n  view:\n    column:\n      text \"key\x1dvalue\"\n      text label\n",
    );
    request.development = false;
    let source = "export function read() { return 'left\x1eS\x1eright' }";
    std::fs::write(request.app.join("app.ts"), source).unwrap();
    let site = crate::prepare(&request).unwrap();
    let (_, module) = site
        .files
        .iter()
        .find(|(name, _)| name.ends_with(".mjs"))
        .unwrap();
    assert!(std::str::from_utf8(module)
        .unwrap()
        .contains("left\x1eS\x1eright"));
}

#[test]
fn seeded_tx_css_dedup_shorthands_clean_floats_and_compact_rows() {
    // 1. Clean f32->f64 float formatting & -0 normalization.
    assert_eq!(fmt_css_num(-0.0_f64), "0");
    assert_eq!(fmt_css_num(f64::from(-0.3_f32)), "-0.3");
    assert_eq!(fmt_css_num(f64::from(0.1_f32)), "0.1");

    // 2. Dynamic longhand blocks 4-edge shorthand collapse.
    let mut excluded = BTreeSet::new();
    excluded.insert(StyleId::PaddingTop);
    let body = "padding-top:8px;padding-right:8px;padding-bottom:8px;padding-left:8px;";
    let kept = normalize_css("", body, &excluded);
    assert!(kept.contains("padding-top:8px;"), "{kept}");
    assert!(!kept.contains("padding:8px;"), "{kept}");

    let collapsed = normalize_css("", body, &BTreeSet::new());
    assert_eq!(collapsed, "padding:8px;");

    // 3. Repeated 20-card list hoists `.e0{...}` and shrinks raw HTML by >= 40%,
    // while fragment builds keep static styles inline (0 `.e` classes).
    let mut cards = String::from(
        "component App\n  view\n    column padding=24 gap=16\n      text \"Catalog\" letter-spacing=-0.3\n",
    );
    for i in 0..20 {
        cards.push_str(&format!(
            "      column padding=20 gap=8 background-color=\"#ffffff\" border-radius=12 border-width=1 border-color=\"#e7e5e4\"\n        text \"Card {i}\" font-size=16 font-weight=700 color=\"#1c1917\"\n"
        ));
    }
    let (_temp, mut request) = fixture(&cards);
    request.development = false;
    let res = crate::build(&request);
    assert_eq!(res.exit_code, 0, "{:?}", res.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(!html.contains('\x1d'));
    assert!(html.contains("border-color:#e7e5e4ff;"));
    assert!(html.contains("border-width:1px;"));
    assert!(html.contains(".e0{"), "hoisted class emitted: {html}");
    assert!(
        html.contains("letter-spacing:-0.3px;"),
        "clean f32 float emitted: {html}"
    );
    assert!(!html.contains("-0.300000"), "no f32 widening noise: {html}");
    assert!(
        html.contains("padding:20px;") && html.contains("border-radius:12px;"),
        "4-edge shorthands collapsed: {html}"
    );

    request.out = request.out.with_file_name("fragment");
    request.fragment = Some("mount".into());
    let res_frag = crate::build(&request);
    assert_eq!(res_frag.exit_code, 0, "{:?}", res_frag.findings);
    let frag = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(
        !frag.contains(".e0{"),
        "fragment builds must not hoist .e<id> classes: {frag}"
    );
    assert!(
        html.len() * 100 <= frag.len() * 65,
        "hoisted HTML ({}) must shrink significantly vs inline ({})",
        html.len(),
        frag.len()
    );

    // 4. Live transactional page folds adjacent static JS CSS literals and omits ,press:null.
    let live_src = "routes nav\n  home \"/\" render=build\n  notfound render=build\ncomponent App\n  state items = [\"A\", \"B\"]\n  action follow(url: string)\n    nav = go(nav, url)\n  action add\n    items = items.concat([\"C\"])\n  view\n    column navigationKey=`${top(nav).id}` navigate=follow padding=16 gap=8\n      for it in items key=it\n        column padding=12 background-color=\"#fafaf9\" border-radius=8\n          text it color=\"#1c1917\" font-size=15\n      button press=add\n        text \"Add\"\n";
    let (_live_temp, mut live) = fixture(live_src);
    live.development = false;
    let res2 = crate::build(&live);
    assert_eq!(res2.exit_code, 0, "{:?}", res2.findings);
    let live_html = std::fs::read_to_string(live.out.join("index.html")).unwrap();
    assert!(
        !live_html.contains(",press:null"),
        "non-interactive rows must omit ,press:null"
    );
    assert!(
        !live_html.contains(";\"+\""),
        "adjacent static JS style literals must be folded"
    );
}

#[test]
fn nested_workers_preserve_tokens() {
    let mut root = Sheet {
        enabled: true,
        mark: "&\x1d".into(),
        ..Sheet::default()
    };
    root.intern("padding:12px;").unwrap();
    let mut outer = root.for_thread();
    let mut inner = outer.for_thread();
    let inner_attr = inner.html_attr("flex-direction:column;display:flex;");
    let outer_attr = outer.html_attr("padding:12px;");
    outer.merge(inner, 0);
    root.merge(outer, 0);
    let attrs = root.resolve(
        &(inner_attr + &outer_attr),
        &BTreeSet::new(),
        &mut BTreeSet::new(),
    );
    assert_eq!(
        attrs,
        r#" style="flex-direction:column;display:flex;" style="padding:12px;""#
    );
}

#[test]
fn inline_styles_share_the_static_prefix_and_keep_the_live_width() {
    let mut source = String::from(
        "component App:\n  state wide = false\n  action toggle:\n    wide = !wide\n  view:\n    column --ink=\"#114477\":\n      button \"Change\" press=toggle\n",
    );
    for i in 0..48 {
        source.push_str(&format!(
            "      text \"Card {i}\" padding=8 color=\"#115599\" width=(wide ? 220 : 180)\n"
        ));
    }
    let html = crate::expr_tests::build(&source).unwrap();
    let js = crate::component_factories::component_dom::extract_scripts(&html);
    assert_eq!(js.matches("padding:8px;").count(), 1);
    assert!(js.contains("width:220px;"));
    assert!(!js.contains('\0'));
}

#[test]
fn style_expression_folds_only_json_strings() {
    for part in [
        r#""""#,
        r#""color:red;""#,
        " \t\"blue\"\r\n",
        r#""café\u003c""#,
        r#""a"+value+"b""#,
        "\"raw\tcontrol\"",
        "value",
    ] {
        let decoded = serde_json::from_str::<String>(part).ok();
        assert_eq!(literal_css(&[part.into()]), decoded, "{part:?}");
        let expected = match decoded {
            Some(css) => crate::resource::quote(&format!("a{css}b")),
            None => format!(r#""a"+{part}+"b""#),
        };
        assert_eq!(
            style_expression(vec![part.into(), r#""b""#.into()], Some("a".into())),
            expected,
            "{part:?}"
        );
    }
}

#[test]
fn documents_resolve_a_detached_script_once_per_class_set() {
    let mut sheet = Sheet {
        enabled: true,
        mark: "&\x1d".into(),
        slot: "&\x1dS&\x1d".into(),
        ..Default::default()
    };
    let css = "padding:8px;color:#223344";
    let script = Arc::new(sheet.html_attr(css));
    let mut files = BTreeMap::new();
    let mut scripts = crate::route_documents::Modules::new();
    for (file, rows) in [("a", 0), ("b", 9), ("c", 0), ("d", 9)] {
        sheet.next_doc();
        let mut html = format!("<style>{}</style>", sheet.slot);
        for _ in 0..rows {
            html.push_str(&sheet.html_attr(css));
        }
        files.insert(file.to_owned(), html.into_bytes());
        scripts.insert(file.to_owned(), script.clone());
    }
    files.insert("plain".into(), b"<main></main>".to_vec());
    scripts.insert("plain".into(), Arc::new("start()".into()));
    let plain = files["plain"].as_ptr();
    files.insert("script-only".into(), b"<main></main>".to_vec());
    scripts.insert("script-only".into(), script);
    sheet.finalize_files(
        &files.keys().cloned().collect(),
        &mut files,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        Some(&mut scripts),
    );
    assert_eq!(scripts["a"].as_str(), format!(" style=\"{css}\""));
    assert_eq!(scripts["b"].as_str(), " class=\"e0\"");
    assert_eq!(files["plain"].as_ptr(), plain);
    assert!(Arc::ptr_eq(&scripts["script-only"], &scripts["a"]));
    let copies: BTreeSet<_> = ["a", "b", "c", "d"]
        .map(|key| Arc::as_ptr(&scripts[key]))
        .into_iter()
        .collect();
    assert_eq!(copies.len(), 2);
    for file in ["a", "c"] {
        assert_eq!(files[file], b"<style></style>");
    }
    for file in ["b", "d"] {
        assert!(files[file].starts_with(format!("<style>.e0{{{css}}}</style>").as_bytes()));
    }
}

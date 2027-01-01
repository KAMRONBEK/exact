use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;

const RENDERS: [&str; 2] = ["client", "build"];
const VIEWS: usize = 7;
const LINES: usize = 24;

type Table = BTreeMap<String, String>;

/// Each view reads `LINES` messages of its own and `shared`.
fn source(render: &str) -> String {
    let mut source = "routes nav:\n  v0 \"/\" render=client\n".to_owned();
    for view in 1..VIEWS {
        writeln!(source, "  v{view} \"/v{view}\" render=client").unwrap();
    }
    source.push_str(
        "component App:\n  state count = 1\n  action more:\n    count = count + 1\n  action visit(url: string):\n    nav = push(nav, url)\n  view:\n    \
         main navigationKey=top(nav).id.toString() navigate=visit:\n      button \"More\" press=more\n",
    );
    for view in 0..VIEWS {
        writeln!(
            source,
            "      if top(nav).name == \"v{view}\":\n        column:"
        )
        .unwrap();
        writeln!(source, "          text t(\"shared\")").unwrap();
        for line in 0..LINES {
            writeln!(source, "          text t(\"v{view}.{line}\")").unwrap();
        }
    }
    source.replace("render=client", &format!("render={render}"))
}

fn english(text: &str) -> Table {
    let views = (0..VIEWS).flat_map(|v| (0..LINES).map(move |i| (v, i)));
    let table = views.map(|(v, i)| (format!("v{v}.{i}"), format!("EN v{v} {i}{text}")));
    table.chain([("shared".into(), "SHARED".into())]).collect()
}

fn app(source: &str, english: &Table) -> (tempfile::TempDir, crate::Build) {
    let (temp, request) = crate::regressions_tests::fixture(source);
    let config = r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":SHELL}}"#;
    let shell = source.contains("render=client").to_string();
    fs::write(
        request.app.join("app.json"),
        config.replace("SHELL", &shell),
    )
    .unwrap();
    let strings = request.app.join("strings");
    fs::create_dir(&strings).unwrap();
    let write = |tag: &str, table: &Table| {
        let table = serde_json::to_vec(table).unwrap();
        fs::write(strings.join(tag), table).unwrap();
    };
    write("en.json", english);
    // German lacks `v2.1`.
    let mut german = english.clone();
    german.remove("v2.1");
    for text in german.values_mut() {
        *text = text.replace("EN", "DE");
    }
    write("de.json", &german);
    (temp, request)
}

fn publish(source: &str, english: &Table) -> Table {
    let (_temp, mut request) = app(source, english);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let files = site.files.iter();
    files
        .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
        .collect()
}

fn names(files: &Table) -> BTreeSet<&str> {
    let names = files.keys().filter_map(|n| n.strip_prefix("exact-texts/"));
    names.collect()
}

#[test]
fn each_view_has_a_complete_file_in_each_language() {
    for render in RENDERS {
        let files = publish(&source(render), &english(" and some more words"));
        let names = names(&files);
        let of = |tag: &str| -> BTreeSet<_> {
            names.iter().filter_map(|n| n.strip_prefix(tag)).collect()
        };
        assert_eq!(of("en/"), of("de/"), "{render}");
        assert!(!names.contains("de.json"), "{render}");
        let german = |key: &str| -> Vec<Value> {
            let files = of("de/")
                .into_iter()
                .map(|id| &files[&format!("exact-texts/de/{id}")]);
            let tables = files.map(|text| serde_json::from_str::<Value>(text).unwrap());
            tables.filter(|table| table.get(key).is_some()).collect()
        };
        for table in german("v2.1") {
            assert_eq!(table["v2.0"], "DE v2 0 and some more words", "{render}");
            assert_eq!(table["v2.1"], "EN v2 1 and some more words", "{render}");
            assert!(table.get("v1.0").is_none(), "{render}: {table}");
        }
        assert!(!german("v2.1").is_empty(), "{render}");
        for (name, text) in &files {
            let own = name.starts_with("exact-texts/") || name == "v2/index.html";
            assert!(own || !text.contains("EN v2 "), "{render}: {name}");
        }
    }
}

#[test]
fn a_file_keeps_its_name_until_its_keys_or_placeholders_change() {
    for render in RENDERS {
        let (source, table) = (source(render), english(" and some more words"));
        let first = publish(&source, &table);
        let reworded = publish(&source, &english(" in other words, as many"));
        assert_eq!(names(&first), names(&reworded), "{render}");
        assert_ne!(first, reworded, "{render}");

        let read = "t(\"v2.0\")";
        let mut renamed = table.clone();
        renamed.insert("title".into(), renamed["v2.0"].clone());
        let title = publish(&source.replace(read, "t(\"title\")"), &renamed);
        assert_ne!(names(&first), names(&title), "{render}");

        let mut counted = table.clone();
        counted.insert("v2.0".into(), "EN v2 0 {count}".into());
        let count = source.replace(read, "t(\"v2.0\", count=count.toString())");
        assert_ne!(names(&first), names(&publish(&count, &counted)), "{render}");
    }
}

#[test]
fn a_small_table_stays_in_the_script() {
    for render in RENDERS {
        let mut table = english("");
        table.values_mut().for_each(|text| *text = "EN".into());
        let files = publish(&source(render), &table);
        assert_eq!(names(&files), BTreeSet::from(["de.json"]), "{render}");
    }
}

#[test]
fn a_page_outside_the_split_finds_the_whole_file() {
    // A small table leaves a page with the script of such a page.
    let mut table = english("");
    table.values_mut().for_each(|text| *text = "EN".into());
    let whole = publish(&source("build"), &table)["index.html"].clone();
    for (page, kept) in [(whole.as_str(), true), ("<p>EN</p>", false)] {
        let files = [("index.html", page), ("exact-texts/de.json", "{}")];
        let mut files = files.map(|(name, text)| (name.into(), text.into())).into();
        super::drop_whole(&mut files, ["en", "de"].into_iter());
        assert_eq!(files.contains_key("exact-texts/de.json"), kept);
    }
}

/// An open page takes a saved word from the one file of its language (LLP 1243.001 D5).
#[test]
fn a_development_shell_splits_its_views_and_keeps_whole_languages() {
    let mut source = source("client");
    for view in VIEWS..8 {
        let route = format!("  v{view} \"/v{view}\" render=client\ncomponent App:\n");
        source = source.replace("component App:\n", &route);
    }
    let (temp, mut request) = app(&source, &english(" and some more words"));
    request.development = true;
    let mut session = crate::DevSession::default();
    let (built, _) = session.build_observed(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let views = &built.result["regions"]["templates"];
    assert!(views["v1"].is_string(), "{views}");

    // The session names its inputs by their real paths, as the watcher does.
    let app = request.app.canonicalize().unwrap();
    let english = app.join("strings/en.json");
    let words = fs::read_to_string(&english).unwrap();
    let file = "exact-texts/en.json";
    assert!(fs::read_to_string(request.out.join(file))
        .unwrap()
        .contains("EN v1 0 "));
    let runtime = built.result["regions"]["continuation"].as_str().unwrap();
    let runtime = runtime.trim_start_matches('/');
    let script = fs::read_to_string(request.out.join(runtime)).unwrap();
    assert!(!script.contains("EN v1 0 "));
    let words = words
        .replace("EN v1 0 ", "Updated v1 0 ")
        .replace("EN v2 1 ", "Fallback v2 1 ");
    fs::write(&english, words).unwrap();
    let changed = temp.path().join("changed");
    let (tag, _) = session
        .publish_translation(&request.out, &changed, &english)
        .unwrap();
    assert_eq!(tag, "en");
    assert!(fs::read_to_string(changed.join(file))
        .unwrap()
        .contains("Updated v1 0 "));
    let fallback = fs::read_to_string(changed.join("exact-texts/de.json")).unwrap();
    assert!(fallback.contains("Fallback v2 1 "));
    assert!(!fallback.contains("Updated v1 0 "));
    assert_eq!(session.publication_work(), (1, 1));
    assert!(fs::read_to_string(changed.join(runtime)).unwrap() == script);
    request.out = temp.path().join("fresh");
    let (fresh, _) = crate::DevSession::default().build_observed(&request);
    assert_eq!(fresh.exit_code, 0, "{:?}", fresh.findings);
    assert_eq!(fresh.result["regions"], built.result["regions"]);
    assert!(fs::read_to_string(request.out.join(runtime)).unwrap() == script);
    let german = app.join("strings/de.json");
    let words = fs::read_to_string(&german).unwrap();
    fs::write(&german, words.replace("DE v1 0 ", "NEU v1 0 ")).unwrap();
    let edited = temp.path().join("edited");
    let (tag, _) = session
        .publish_translation(&changed, &edited, &german)
        .expect("the word needs no other file");
    assert_eq!(tag, "de");
    let table = fs::read_to_string(edited.join("exact-texts/de.json")).unwrap();
    assert!(table.contains("NEU v1 0 "), "{table}");
}

#[test]
fn a_single_script_leaves_a_large_base_table_in_its_file() {
    let mut source = source("client");
    for i in 1..VIEWS {
        source = source.replace(&format!("  v{i} \"/v{i}\" render=client\n"), "");
    }
    source = source
        .replace("  state count", "  state page = \"v0\"\n  state count")
        .replace("if top(nav).name", "if page");
    let mut table = english("");
    let bytes: usize = table.iter().map(|(key, text)| key.len() + text.len()).sum();
    table
        .get_mut("shared")
        .unwrap()
        .push_str(&"x".repeat(super::LEAST - bytes - 1));
    for large in [false, true] {
        let files = publish(&source, &table);
        assert_eq!(names(&files).contains("en.json"), large);
        let script = files
            .iter()
            .find(|(name, _)| name.ends_with(".js"))
            .unwrap()
            .1;
        assert_eq!(script.contains("EN v2 1"), !large);
        if large {
            let german: Value = serde_json::from_str(&files["exact-texts/de.json"]).unwrap();
            assert_eq!(german["v2.1"], "EN v2 1");
        }
        table.get_mut("shared").unwrap().push('x');
    }
}

#[test]
fn deferred_request_regions_keep_their_base_in_the_script_only() {
    let source = source("build").replace("/v2\" render=build", "/v2/:id\" render=request");
    let files = publish(&source, &english(" and some more words"));
    assert!(files.keys().any(|path| path.starts_with("regions/")));
    assert_eq!(names(&files), BTreeSet::from(["de.json"]));
    assert!(!files["exact-texts/de.json"].contains("EN v2 1 "));
}

#[test]
fn a_linked_site_prepares_only_sparse_whole_language_files() {
    let (_temp, request) = app(&source("build"), &english(" and some more words"));
    let (compiled, _) = contract::compile_path_mapped(&request.app.join("app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let mut census = crate::census::Census::default();
    census.tx_split = true;
    assert!(super::heavy(&plan));
    let mut files = BTreeMap::new();
    crate::texts::assets(&plan, &census, &mut files);
    let german: Value = serde_json::from_slice(&files["exact-texts/de.json"]).unwrap();
    assert!(german.get("v2.1").is_none());
    assert!(!files.contains_key("exact-texts/en.json"));
}

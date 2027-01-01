use super::*;
use serde_json::json;

/// A site of one document whose views have the addresses in `paths`.
struct Page {
    dir: tempfile::TempDir,
    views: Views,
}

fn page(revision: &str, paths: [(&str, &str); 2], runtime: &str, opening: &str) -> Page {
    let dir = tempfile::tempdir().unwrap();
    let digests: BTreeMap<_, _> = paths
        .iter()
        .map(|(_, path)| (format!("/{path}"), format!("sha256-{path}")))
        .chain([(format!("/{runtime}"), "sha256-runtime".into())])
        .collect();
    let map = json!({"imports": {"regions/": "/regions/"}, "integrity": digests});
    let table: BTreeMap<_, _> = paths.into();
    // A page with a head of its own has a document in a folder, and a site can give its map an id.
    let entry = dir.path().join("docs/regions");
    fs::create_dir_all(&entry).unwrap();
    for (folder, id, capture) in [
        (dir.path(), "", ""),
        (&entry, "id=\"map\" ", "<script>capture()</script>"),
    ] {
        fs::write(
            folder.join("index.html"),
            format!(
                "<html><body class=page>{capture}{opening}<script {id}type=\"importmap\">{map}</script><script>{} import('{runtime}')</script></body></html>",
                json!(table)
            ),
        )
        .unwrap();
    }
    fs::write(dir.path().join("provenance.json"), revision).unwrap();
    fs::create_dir(dir.path().join("regions")).unwrap();
    let templates: BTreeMap<_, _> = paths.map(|(name, path)| (name, format!("/{path}"))).into();
    let result = json!({"regions": {"client_shell": true, "templates": templates}});
    let views = Views::read(&result, revision).unwrap();
    Page { dir, views }
}

fn follow(before: &Page, after: &mut Page) {
    after
        .views
        .follow(&before.views, before.dir.path(), after.dir.path());
}

const PATHS: [(&str, &str); 2] = [("one", "regions/a.js"), ("two", "regions/b.js")];
/// The changed view sorts after the other one, so the import map lists them in another order.
const EDITED: [(&str, &str); 2] = [("one", "regions/z.js"), ("two", "regions/b.js")];

#[test]
fn a_page_takes_changed_views_through_several_builds() {
    let first = page("r-1", PATHS, "regions/run.js", "<p>One");
    let mut second = page("r-2", EDITED, "regions/run.js", "<p>Edited");
    follow(&first, &mut second);
    let mut third = page("r-3", PATHS, "regions/run.js", "<p>One");
    follow(&second, &mut third);
    for revision in ["r-1", "r-2", "r-3"] {
        let answer: serde_json::Value =
            serde_json::from_str(&third.views.answer(revision).unwrap()).unwrap();
        assert_eq!(
            answer,
            json!({"revision": "r-3", "paths": {"one": "regions/a.js", "two": "regions/b.js"}})
        );
    }
    for revision in ["r-0", "r-4", "other-2", "r"] {
        assert_eq!(third.views.answer(revision), None, "{revision}");
    }
}

#[test]
fn a_page_reloads_when_anything_but_its_views_changes() {
    let first = page("r-1", PATHS, "regions/run.js", "");
    let refused = |mut next: Page, why: &str| {
        follow(&first, &mut next);
        assert_eq!(next.views.answer("r-1"), None, "{why}");
        assert!(next.views.answer("r-2").is_some());
    };
    refused(
        page("r-2", EDITED, "regions/new.js", ""),
        "the shared script",
    );
    refused(
        page("r-2", EDITED, "regions/run.js", "<script>listen()</script>"),
        "the script before the opening markup",
    );
    refused(
        page(
            "r-2",
            [("one", "regions/a.js"), ("three", "regions/b.js")],
            "regions/run.js",
            "",
        ),
        "the names of the views",
    );
    let style = page("r-2", EDITED, "regions/run.js", "");
    fs::write(style.dir.path().join("site.css"), "p{}").unwrap();
    refused(style, "another file");
    for document in ["index.html", "docs/regions/index.html"] {
        let status = page("r-2", EDITED, "regions/run.js", "");
        let file = status.dir.path().join(document);
        let html = fs::read_to_string(&file).unwrap();
        fs::write(&file, html.replace("<html>", "<html lang=en>")).unwrap();
        refused(status, document);
    }
    // An app's own HTML file draws what it holds.
    let asset = |revision, text| {
        let site = page(revision, PATHS, "regions/run.js", "");
        let html = format!("<body>{text}<script></script>");
        fs::write(site.dir.path().join("docs/frame.html"), html).unwrap();
        site
    };
    let mut next = asset("r-2", "New");
    follow(&asset("r-1", "Old"), &mut next);
    assert_eq!(next.views.answer("r-1"), None);
}

#[test]
fn only_a_client_shell_has_views_that_a_page_can_take() {
    let templates = json!({"one": "/regions/a.js"});
    assert!(Views::read(&json!({"regions": {"templates": templates}}), "r-1").is_none());
    assert!(Views::read(&json!({}), "r-1").is_none());
}

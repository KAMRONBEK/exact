//! `web_routes.separate` and the report beside it (LLP 1177.022.000). The fixtures put a
//! marker in each route's view, and the checks look for it in the published files.
use crate::census::{Census, PublicationWork};
use crate::{build_for, drawing, Build, ColdEntries, Envelope};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn paragraphs(marker: &str, count: usize) -> String {
    (0..count)
        .map(|i| format!("        text \"{marker} paragraph {i}\"\n"))
        .collect()
}

/// Two routes, a shared counter and `count` paragraphs on each. `admin` opens the second
/// route's conditional and `extra` adds a button to the shared part.
fn app(admin: &str, extra: &str, count: usize) -> String {
    format!(
        "routes nav:\n  home \"/\" render=build:\n    admin \"/admin\" render=build\n\
         component App:\n  state n = 0\n  action inc:\n    n = n + 1\n  action go:\n    {}\n  view:\n    column:\n\
         \x20     link href=path(\"admin\"):\n        text \"Admin\"\n\
         \x20     button press=inc:\n        text `count ${{n}}`\n{extra}\
         \x20     if top(nav).name == \"home\":\n{}        text `home ${{n}}`\n\
         \x20     {admin}:\n{}        text `admin ${{n}}`\n",
        if extra.is_empty() { "n = 0" } else { extra_action(extra) },
        paragraphs("HOME-VIEW", count),
        paragraphs("ADMIN-VIEW", count),
    )
}

const OWN: &str = "if top(nav).name == \"admin\"";
const PUSHES: &str = "      button press=go title=\"push\":\n        text \"Go\"\n";
const OPENS: &str = "      button press=go title=\"open\":\n        text \"Go\"\n";

fn extra_action(extra: &str) -> &'static str {
    match extra {
        PUSHES => "nav = push(nav, path(\"admin\"))",
        _ => "openURL(\"https://example.com/\")",
    }
}

fn publish(
    source: &str,
    separate: Option<Value>,
    work: PublicationWork,
) -> (Envelope, tempfile::TempDir) {
    let temp = tempfile::tempdir().unwrap();
    let mut manifest = json!({"app": {"id": "test.loading", "name": "Loading"}});
    if let Some(routes) = separate {
        manifest["web_routes"] = json!({ "separate": routes });
    }
    std::fs::write(temp.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(temp.path().join("app.contract"), source).unwrap();
    let result = build(temp.path(), &temp.path().join("site"), work);
    (result, temp)
}

fn build(app: &Path, out: &Path, work: PublicationWork) -> Envelope {
    let mut census = Census::default();
    census.publication_work = std::rc::Rc::new(work);
    build_for(
        &Build {
            app: app.into(),
            out: out.into(),
            development: false,
            fragment: None,
        },
        None,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        crate::Measure::RawOnly,
        &mut census,
    )
}

fn read(temp: &tempfile::TempDir, file: &str) -> String {
    std::fs::read_to_string(temp.path().join("site").join(file)).unwrap()
}

/// The document and every module its first load names, read without the builder's own reader.
fn first_load(temp: &tempfile::TempDir, file: &str) -> String {
    let mut text = read(temp, file);
    let regions = temp.path().join("site/regions");
    let modules: Vec<PathBuf> = std::fs::read_dir(regions)
        .map(|dir| dir.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    let mut added = true;
    let mut seen = std::collections::BTreeSet::new();
    while std::mem::take(&mut added) {
        for path in &modules {
            let name = path.file_name().unwrap().to_str().unwrap();
            let named = text.contains(&format!("import(\"regions/{name}\")"))
                || text.contains(&format!("verifiedRegion(\"regions/{name}\""))
                || text.contains(&format!("src=\"/regions/{name}\""));
            if named && seen.insert(name.to_owned()) {
                text.push_str(&std::fs::read_to_string(path).unwrap());
                added = true;
            }
        }
    }
    text
}

fn refusal(result: &Envelope) -> &str {
    assert_eq!(result.exit_code, 1, "{:?}", result.findings);
    let [finding] = result.findings.as_slice() else {
        panic!("one finding: {:?}", result.findings);
    };
    &finding.message
}

#[test]
fn a_required_route_leaves_the_page_that_carried_it() {
    let source = app(OWN, "", 14);
    let (plain, temp) = publish(&source, None, Default::default());
    assert_eq!(plain.exit_code, 0, "{:?}", plain.findings);
    assert!(first_load(&temp, "index.html").contains("ADMIN-VIEW"));
    let loading = &plain.result["route_loading"];
    assert_eq!(loading["not_separate"]["admin"]["kind"], "carried");
    assert_eq!(loading["blocked_by"], json!([super::WEIGHT]));
    assert!(plain.text.contains("Other pages carry the views of: admin"));

    let (listed, temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert_eq!(listed.exit_code, 0, "{:?}", listed.findings);
    let home = first_load(&temp, "index.html");
    assert!(home.contains("HOME-VIEW") && !home.contains("ADMIN-VIEW"));
    assert!(first_load(&temp, "admin/index.html").contains("ADMIN-VIEW"));
    assert_eq!(
        listed.result["route_loading"]["separate"],
        json!(["admin"]),
        "{}",
        listed.result["route_loading"]
    );
    // The page nobody listed still answers a press without a fetch.
    let index = read(&temp, "index.html");
    assert!(index.contains("addEventListener") && !index.contains("import(\"regions/"));
}

#[test]
fn a_page_that_reads_its_fragment_leaves_a_required_route_out() {
    let source = app(OWN, "", 45)
        .replacen("render=build", "render=request", 1)
        .replace("`home ${n}`", "`home ${fragment(top(nav))}`");
    let (result, temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let home = first_load(&temp, "index.html");
    assert!(!home.contains("ADMIN-VIEW"));
    assert!(home.contains("location.hash.slice(1)"));
}

/// Waiving the weight must not also move a large page's own script behind a fetch.
#[test]
fn a_waived_weight_keeps_a_large_page_inline() {
    let mut source = app(OWN, OPENS, 14);
    let shell: String = (0..120)
        .map(|i| format!("      text `SHELL line {i} of the frame every route shares ${{n}}`\n"))
        .collect();
    source = source.replacen("      link href=", &format!("{shell}      link href="), 1);
    let (result, temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let index = read(&temp, "index.html");
    let script = index.rfind("<script").unwrap();
    assert!(index.len() - script > 16_000, "{}", index.len() - script);
    assert!(index[script..].contains("SHELL line 119"));
    assert!(index[script..].contains("https://example.com/"));
    assert!(!first_load(&temp, "index.html").contains("ADMIN-VIEW"));
}

#[test]
fn a_blocked_route_names_what_blocks_it_and_publishes_nothing() {
    for (source, why) in [
        (
            app(OWN, PUSHES, 14),
            "An action other than a link changes the route",
        ),
        (
            "routes nav:\n  home \"/\" render=build:\n    admin \"/admin\" render=build\n\
             component App:\n  state n = 0\n  action inc:\n    n = n + 1\n  view:\n    column:\n\
             \x20     link href=path(\"admin\"):\n        text \"Admin\"\n\
             \x20     button press=inc:\n        text `count ${n}`\n"
                .to_owned(),
            "No part of the view is drawn for this route alone",
        ),
    ] {
        let (result, temp) = publish(&source, Some(json!(["admin"])), Default::default());
        assert!(refusal(&result).contains(why), "{}", refusal(&result));
        assert_eq!(result.findings[0].id, "web.route-not-separate");
        assert!(!temp.path().join("site").exists());
    }
}

/// An `else` leaves the view where every page loads it.
#[test]
fn an_else_view_is_refused_and_shown_its_source() {
    let (result, _temp) = publish(
        &app("else", "", 14),
        Some(json!(["admin"])),
        Default::default(),
    );
    assert!(
        refusal(&result).contains("index.html"),
        "{}",
        refusal(&result)
    );
    assert!(result.findings[0].range.is_some());
}

#[test]
fn names_are_checked_before_anything_is_built() {
    for (names, why) in [
        (json!(["settings"]), "does not declare"),
        (json!(["admin", "admin"]), "duplicate"),
        (json!("admin"), "array"),
        (json!(["notfound"]), "It is the notfound route"),
    ] {
        let source = app(OWN, "", 2).replacen("component App", "  notfound\ncomponent App", 1);
        let (result, _temp) = publish(&source, Some(names), Default::default());
        assert!(
            result.findings.iter().any(|f| f.message.contains(why)),
            "{:?}",
            result.findings
        );
    }
    let plan = |source: &str| contract::compile(source).unwrap();
    let two = plan(&app(OWN, "", 2));
    let one = plan("routes nav:\n  home \"/\"\ncomponent App:\n  view:\n    text top(nav).name\n");
    for (plan, client_shell, why) in [
        (&two, false, None),
        (&two, true, Some("client shell")),
        (&one, false, Some("two or more routes")),
    ] {
        let manifest = json!({"web_routes": {"separate": ["home"], "client_shell": client_shell}});
        let refused = contract::separate_routes(&manifest, plan).err();
        assert_eq!(refused.is_some(), why.is_some(), "{refused:?}");
        assert!(refused
            .unwrap_or_default()
            .contains(why.unwrap_or_default()));
    }
}

/// A check publishes nothing, so it reads the names and leaves the rest to the release.
#[test]
fn a_check_leaves_separation_to_the_release() {
    // A literal argument leaves out an arm, and a second build checks the references in it.
    let notice = "component Notice(shown: bool):\n  view:\n    column:\n      text \"N\"\n      if shown:\n        text \"Shown\"\n";
    let source = app(OWN, PUSHES, 14) + "      Notice(shown=false)\n" + notice;
    let (result, temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert_eq!(result.findings[0].id, "web.route-not-separate");
    let findings = {
        let mut session = contract::CompileSession::new();
        crate::check_session(&temp.path().join("app.contract"), &mut session)
    };
    assert!(findings.is_empty(), "{findings:?}");
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &target),
            false => drop(std::fs::copy(entry.path(), target).unwrap()),
        }
    }
}

/// `read-routes` with the given routes listed, on the data split it already uses.
fn listed_read_routes(names: Value, work: PublicationWork) -> Envelope {
    read_routes(names, "", work)
}

/// The `read-routes` app with `extra` before the end of its view.
fn read_routes(names: Value, extra: &str, work: PublicationWork) -> Envelope {
    let temp = tempfile::tempdir().unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/route-loading/read-routes");
    copy(&from, temp.path());
    let path = temp.path().join("app.json");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    manifest["web_routes"]["separate"] = names;
    std::fs::write(&path, manifest.to_string()).unwrap();
    let path = temp.path().join("app.contract");
    let source = std::fs::read_to_string(&path).unwrap();
    let end = "      text \"End\"";
    assert!(source.contains(end));
    std::fs::write(&path, source.replace(end, &format!("{extra}{end}"))).unwrap();
    build(temp.path(), &temp.path().join("site"), work)
}

/// The data split leaves a small view in the runtime unless the route is listed, and stays
/// the app's splitter.
#[test]
fn a_required_small_view_moves_within_the_data_split() {
    let plain = listed_read_routes(json!([]), Default::default());
    assert_eq!(plain.exit_code, 0, "{:?}", plain.findings);
    let kept = &plain.result["route_loading"]["not_separate"];
    assert_eq!(kept["about"]["kind"], "carried");
    assert_eq!(kept["person"]["kind"], "carried");

    let listed = listed_read_routes(json!(["about"]), Default::default());
    assert_eq!(listed.exit_code, 0, "{:?}", listed.findings);
    assert_eq!(listed.result["regions"]["data"], json!(true));
    let loading = &listed.result["route_loading"];
    assert_eq!(loading["separate"], json!(["about", "item"]));
    assert_eq!(loading["not_separate"]["person"]["kind"], "carried");
}

/// Seeds: a splitter that leaves a listed route's view in the runtime, or moves only one of
/// its arms, is refused by the build.
#[test]
fn seeded_views_left_in_the_runtime_are_refused() {
    for work in [
        PublicationWork {
            keep_data_views: true,
            ..Default::default()
        },
        PublicationWork {
            one_data_arm: true,
            ..Default::default()
        },
    ] {
        let result = listed_read_routes(json!(["item"]), work);
        assert!(
            refusal(&result).contains("regions/"),
            "{}",
            refusal(&result)
        );
    }
}

#[test]
fn keys_read_the_views_a_script_draws_and_nothing_else() {
    let script = "[{tag:'div',key:'n12'+k},(0,$a.kept)('n7',k),kept('n8',k),['n9'],\"key 'n10'\",\
                  {key:$prior?.key??'n11'+k}]";
    let read: Vec<usize> = super::keys(script).into_iter().collect();
    assert_eq!(read, [7, 8, 11, 12]);
}

/// A route's second view, behind a test the build cannot settle for the other route, is not
/// certified by moving the first.
#[test]
fn an_unsettled_test_is_not_proof() {
    let late = "      if n > 0 && top(nav).name == \"admin\":\n        text \"ADMIN-VIEW late\"\n";
    let source = app(OWN, "", 14) + late;
    let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert!(
        refusal(&result).contains("cannot tie"),
        "{}",
        refusal(&result)
    );
    let (settled, temp) = publish(
        &(app(OWN, "", 14) + "        if n > 0:\n          text \"ADMIN-VIEW late\"\n"),
        Some(json!(["admin"])),
        Default::default(),
    );
    assert_eq!(settled.exit_code, 0, "{:?}", settled.findings);
    assert!(!first_load(&temp, "index.html").contains("ADMIN-VIEW"));
}

#[test]
fn a_first_load_follows_every_form_that_fetches_as_the_page_opens() {
    let html = "<p>src=\"no.js\"</p><script defer src=\"/a.js\"></script>\
                <script>import(\"regions/b.js\");verifiedRegion(\"regions/c.js\",\"s\");\
                const later={x:\"regions/d.js\"};loadRegion(later.x);\
                const regionPress=\"regions/e.js\";import(regionPress)</script>";
    let mut read: Vec<&str> = super::loads(html, true).collect();
    read.sort_unstable();
    assert_eq!(
        read,
        ["a.js", "regions/b.js", "regions/c.js", "regions/e.js"]
    );
}

/// The build cannot settle a second view for the other route, however its test names the route:
/// by a part of the name, by ruling out the other route, or through a component.
#[test]
fn every_form_of_an_unsettled_test_is_seen() {
    let late = |test: &str| format!("      if {test}:\n        text \"ADMIN-VIEW late\"\n");
    let calls = |call: &str, indent: &str| format!("{indent}{call}\n").repeat(3);
    let panel = "component Late:\n  view:\n    column:\n      text \"ADMIN-VIEW late\"\n      text \"More\"\n";
    let flag = "component Flag(show: bool):\n  view:\n    column:\n      text \"Shared\"\n      if show:\n        text \"ADMIN-VIEW late\"\n";
    let fold = "component Fold(show: bool):\n  slot\n  view:\n    column:\n      text \"Fold\"\n      if show:\n        children\n";
    let outer = "component Outer(shown: bool):\n  view:\n    column:\n      text \"Outer\"\n      Flag(show=shown)\n";
    for (name, view) in [
        ("prefix", late("n > 0 && top(nav).name.startsWith(\"adm\")")),
        ("suffix", late("n > 0 && top(nav).name.endsWith(\"min\")")),
        (
            "slice",
            late("n > 0 && top(nav).name.slice(0, 3) == \"adm\""),
        ),
        (
            "list",
            late("n > 0 && [\"admin\", \"none\"].includes(top(nav).name)"),
        ),
        (
            "others ruled out",
            late("n > 0 && top(nav).name != \"home\""),
        ),
        (
            "component",
            "      if n > 0 && top(nav).name == \"admin\":\n".to_owned()
                + &calls("Late()", "        ")
                + panel,
        ),
        (
            "argument",
            calls("Flag(show=n > 0 && top(nav).name == \"admin\")", "      ") + flag,
        ),
        (
            "forwarded argument",
            calls("Outer(shown=n > 0 && top(nav).name == \"admin\")", "      ") + outer + flag,
        ),
        (
            "lower case",
            late("n > 0 && top(nav).name.toLowerCase() == \"admin\""),
        ),
        ("address", late("n > 0 && top(nav).url == \"/admin\"")),
        ("parameter", late("n > 0 && top(nav).params.id == \"7\"")),
        (
            "loop",
            "      for i in range(n > 0 && top(nav).name == \"admin\" ? 1 : 0) key=i:\n        text \"ADMIN-VIEW late\"\n".into(),
        ),
        (
            "list of the stack",
            late("n > 0 && stack(nav).map(e => e.name).includes(\"admin\")"),
        ),
        (
            "tab",
            "      for t in nav.tabs key=t.name:\n        if n > 0 && t.name == \"admin\":\n          text \"ADMIN-VIEW late\"\n".into(),
        ),
        (
            "argument inside each view",
            ["home", "admin"].map(|route| format!(
                "      if top(nav).name == \"{route}\":\n        Flag(show=n > 0 && top(nav).name == \"admin\")\n"
            )).concat() + flag,
        ),
        ("saved router", late("n > 0 && top(saved).name == \"admin\"")),
        (
            "children",
            "      Fold(show=n > 0 && top(nav).name == \"admin\"):\n        text \"ADMIN-VIEW late\"\n".repeat(2) + fold,
        ),
        (
            "match in a loop over names",
            "      Flag(show=false)\n      for name in stack(nav).map(e => e.name) key=name:\n".to_owned()
                + "        match name.split(\"-\").at(0):\n          some(part):\n"
                + "            Flag(show=n > 0 && part == \"admin\")\n          none:\n            text \"None\"\n"
                + flag,
        ),
        (
            "loop in a loop over names",
            "      Flag(show=false)\n      for name in stack(nav).map(e => e.name) key=name:\n".to_owned()
                + "        for part in name.split(\"-\") key=part:\n"
                + "          Flag(show=n > 0 && part == \"admin\")\n"
                + flag,
        ),
        (
            "match on a visit",
            "      Flag(show=n > 99)\n      match stack(nav).at(-1):\n        some(e):\n".to_owned()
                + "          Flag(show=n > 0 && e.name == \"admin\")\n        none:\n          text \"None\"\n"
                + flag,
        ),
        (
            "loop over saved names",
            "      Flag(show=false)\n      for name in stack(saved).map(e => e.name) key=name:\n".to_owned()
                + "        Flag(show=n > 0 && name == \"admin\")\n"
                + flag,
        ),
        (
            "loop over names",
            "      Flag(show=false)\n      for name in stack(nav).map(e => e.name) key=name:\n".to_owned()
                + "        Flag(show=n > 0 && name == \"admin\")\n"
                + flag,
        ),
        (
            "visit in a let",
            "      for e in stack(nav) key=e.id:\n        let late = n > 0 && e.name == \"admin\"\n".to_owned()
                + "        if n > 0:\n          if late:\n            text \"ADMIN-VIEW late\"\n",
        ),
        (
            "else of another route",
            "      if n < 1 && top(nav).name == \"home\":\n        text \"Shared\"\n".to_owned()
                + "      else:\n        text \"ADMIN-VIEW late\"\n",
        ),
    ] {
        let mut source = app(OWN, "", 14) + &view;
        if name.contains("saved") {
            source = source.replacen("  state n = 0\n", "  state n = 0\n  state saved = nav\n", 1);
        }
        if name == "parameter" {
            let item = "    item \"/item/:id\" render=request\n";
            source = source.replacen("    admin", &format!("{item}    admin"), 1);
        }
        let (result, temp) = publish(&source, None, Default::default());
        assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
        assert!(
            first_load(&temp, "index.html").contains("ADMIN-VIEW late"),
            "{name}"
        );
        let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
        assert_eq!(result.exit_code, 1, "{name}: {}", result.result);
        assert!(
            refusal(&result).contains("cannot tie"),
            "{name}: {}",
            refusal(&result)
        );
    }
    // A shared view may depend on the state, on the depth of the stack, or on a settled name, and
    // another page may draw the component on its own.
    let settled =
        "      if top(nav).name == \"home\":\n        if n > 0:\n          text \"More\"\n";
    let both = "      if top(nav).name == \"home\":\n".to_owned()
        + &calls("Late()", "        ")
        + "      if n > 0 && top(nav).name == \"admin\":\n        Late()\n"
        + panel;
    let fragment = late("n > 0 && fragment(top(nav)) == \"heading\"");
    let depth = late("n > 0 && stack(nav).length > 1");
    for view in [depth, fragment, settled.into(), both] {
        let source = app(OWN, "", 14) + &view.replace("ADMIN-VIEW late", "Back");
        let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
        assert_eq!(result.exit_code, 0, "{view}: {:?}", result.findings);
    }
}

/// A dormant page holds no view of its own. The module that wakes it does.
#[test]
fn a_dormant_page_answers_for_the_module_that_wakes_it() {
    let shell: String = (0..120)
        .map(|i| format!("      text `SHELL line {i} of the frame every route shares ${{n}}`\n"))
        .collect();
    let source =
        app(OWN, "", 120).replacen("      link href=", &format!("{shell}      link href="), 1);
    let dormant = |temp: &tempfile::TempDir| {
        let index = read(temp, "index.html");
        assert!(index.contains("type=\"importmap\"") && super::keys(&index).is_empty());
    };
    let (result, temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    dormant(&temp);

    let late = "      if n > 0 && top(nav).name == \"admin\":\n        text \"ADMIN-VIEW late\"\n";
    let source = source + late;
    let (result, temp) = publish(&source, None, Default::default());
    dormant(&temp);
    let loading = &result.result["route_loading"];
    assert_eq!(
        loading["not_separate"]["admin"]["kind"], "untraced",
        "{loading}"
    );
    let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert!(
        refusal(&result).contains("cannot tie"),
        "{}",
        refusal(&result)
    );
}

/// Every page draws the root of each tab, so no tab loads separately. A tab panel waits instead.
#[test]
fn a_loop_over_the_tabs_opens_each_root() {
    let report = |panel: &str| {
        let source = format!(
            "routes nav:\n  tab home \"/\" render=build\n  tab admin \"/admin\" render=build\n\
             component App:\n  state n = 0\n  action inc:\n    n = n + 1\n  view:\n    column:\n\
             \x20     button press=inc:\n        text `count ${{n}}`\n\
             \x20     for t in nav.tabs key=t.name:\n        column{panel}:\n\
             \x20           for e in t.stack key=e.id:\n              column:\n\
             \x20               if e.name == \"home\":\n                  text \"HOME-VIEW\"\n\
             \x20               if e.name == \"admin\":\n                  text \"ADMIN-VIEW\"\n"
        );
        let (result, _temp) = publish(&source, None, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        result.result["route_loading"]["not_separate"]["admin"]["kind"].clone()
    };
    assert_eq!(report(""), "always_open");
    let inner = report(" id=t.name role=\"tabpanel\":\n          column");
    assert_eq!(inner, "always_open");
    assert_ne!(report(" id=t.name role=\"tabpanel\""), "always_open");
}

/// A loop over the stack draws the first root under every page, whatever its key.
#[test]
fn a_loop_over_the_stack_opens_the_first_root() {
    let kinds = |routes: &str, key: &str, names: [&str; 2]| {
        let views = names.map(|name| {
            format!("        if e.name == \"{name}\":\n          text \"VIEW {name}\"\n")
        });
        let source = format!(
            "routes nav:\n{routes}component App:\n  view:\n    column:\n\
             \x20     for e in stack(nav) key={key}:\n{}",
            views.concat()
        );
        let (result, _temp) = publish(&source, None, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let loading = result.result["route_loading"]["not_separate"].clone();
        names.map(|name| loading[name]["kind"].clone())
    };
    let flat = "  home \"/\" render=build\n  about \"/about\" render=build\n";
    for key in ["e.id", "`visit-${e.id}`"] {
        let [home, about] = kinds(flat, key, ["home", "about"]);
        assert_eq!(home, "always_open");
        assert_ne!(about, "always_open");
    }
    // The tab under a section is the root of the section's own page.
    let nested = "  section \"/section\" render=build:\n    tab home \"/\" render=build:\n      detail \"/detail\" render=build\n";
    let [home, detail] = kinds(nested, "e.id", ["home", "detail"]);
    assert_eq!(home, "always_open");
    assert_ne!(detail, "always_open");
}

/// Routes that only share a view have none to load separately.
#[test]
fn a_view_that_two_routes_share_is_neither_routes_own() {
    let source = "routes nav:\n  home \"/\" render=build\n  docs \"/docs\" render=build\n  help \"/help\" render=build\n\
        component App:\n  view:\n    column:\n      if top(nav).name == \"home\":\n        text \"HOME-VIEW\"\n\
        \x20     if [\"docs\", \"help\"].includes(top(nav).name):\n        text \"SUPPORT-VIEW\"\n";
    let (result, _temp) = publish(source, Some(json!(["docs"])), Default::default());
    assert!(
        refusal(&result).contains("cannot tie"),
        "{}",
        refusal(&result)
    );
}

/// The transactional split opens a route without a parent as a tab, which the router does not.
#[test]
fn a_parentless_route_gets_no_waiver() {
    let nested = "  home \"/\" render=build:\n    admin";
    let follow = |source: String| {
        let handler = "  action follow(url: string):\n    nav = go(nav, url)\n  action go:";
        source.replacen("  action go:", handler, 1).replacen(
            "    column:\n",
            "    column navigationKey=`${top(nav).id}` navigate=follow:\n",
            1,
        )
    };
    for flat in [
        "  tab home \"/\" render=build\n  admin",
        "  home \"/\" render=build\n  admin",
    ] {
        let depth = "      text `depth ${depth(nav)}`\n";
        let source = follow(app(OWN, "", 14) + depth).replacen(nested, flat, 1);
        let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
        let why = refusal(&result);
        assert!(why.contains("index.html carries its view"), "{flat}: {why}");
    }
}

/// The split does not follow a press from a component's action to the one its caller passes.
#[test]
fn a_component_that_passes_a_press_on_gets_no_waiver() {
    let relay = |target: &str| {
        let actions = "  action open(name: string):\n    TARGET\n  view:".replace("TARGET", target);
        app(OWN, "", 14).replacen("  view:", &actions, 1)
            + &"      Press(act=open)\n".repeat(2)
            + "component Press(act: action(string)):\n  action pressed:\n    act(\"admin\")\n"
            + "  view:\n    button press=pressed:\n      text \"Open\"\n"
    };
    let listed = Some(json!(["admin"]));
    let (result, _temp) = publish(&relay("n = n + 1"), listed.clone(), Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let moves = relay("nav = push(nav, path(\"admin\"))");
    let (result, _temp) = publish(&moves, listed, Default::default());
    let why = refusal(&result);
    assert!(why.contains("index.html carries its view"), "{why}");
}

/// A trail names the admin page while a page above it is open, so its test holds on no first page.
#[test]
fn a_view_that_no_page_draws_still_belongs_to_the_route_it_is_written_for() {
    let source = app(OWN, "", 14).replacen(
        "admin \"/admin\" render=build",
        "admin \"/admin\" render=build:\n      reports \"/admin/reports\" render=build",
        1,
    ) + "      for e in stack(nav) key=e.id:\n        if e.name == \"admin\":\n          if top(nav).name != \"admin\":\n            text \"ADMIN-VIEW trail\"\n";
    let (result, temp) = publish(&source, None, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let carried = first_load(&temp, "index.html").contains("ADMIN-VIEW trail");
    let (result, _temp) = publish(&source, Some(json!(["admin"])), Default::default());
    assert!(carried, "{}", result.result);
    assert_eq!(result.exit_code, 1, "{}", result.result);
}

/// Views of one shape share an emitter that computes their keys, so no script spells them.
#[test]
fn an_unsettled_view_with_a_computed_key_is_refused() {
    let views = ["North", "South"].map(|to| {
        format!(
            "        column:\n          button press=choose(\"{to}\"):\n            text draft\n"
        )
    });
    let extra = "      if count > 0 && entry.name == \"about\":\n".to_owned() + &views.concat();
    let result = read_routes(json!(["about"]), &extra, Default::default());
    assert_eq!(result.exit_code, 1, "{}", result.result);
    assert!(
        refusal(&result).contains("cannot tie"),
        "{}",
        refusal(&result)
    );
}

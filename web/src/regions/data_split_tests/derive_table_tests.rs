//! Where a client shell publishes the derives that share a factory. The browser test of the same
//! app is `web/tests/route-loading/derived-counts.mjs`.
use super::*;

const COUNTS: &str = "web/tests/route-loading/derived-counts";
/// The code of `visible_…`.
const FILTER: &str = ".filter((a0,a1)=>(a0[2]>=";

/// What a build publishes of the app after `edits`, for one document or one for each route.
fn site(
    shell: bool,
    edits: &[(&str, &str)],
    work: PublicationWork,
) -> (Value, BTreeMap<PathBuf, Vec<u8>>) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(COUNTS);
    let app = tempfile::tempdir().unwrap();
    let mut config: Value =
        serde_json::from_slice(&std::fs::read(from.join("app.json")).unwrap()).unwrap();
    config["web_routes"]["client_shell"] = shell.into();
    std::fs::write(app.path().join("app.json"), config.to_string()).unwrap();
    let mut source = std::fs::read_to_string(from.join("app.contract")).unwrap();
    for (text, by) in edits {
        assert_eq!(source.matches(text).count(), 1, "{text}");
        source = source.replace(text, by);
    }
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    published(app.path(), work)
}

/// The counts that the first script and each page's view name, after `edits` to the app. Each
/// stands beside the filter that it counts.
fn counts(
    shell: bool,
    edits: &[(&str, &str)],
) -> (BTreeSet<String>, BTreeMap<String, BTreeSet<String>>) {
    let (regions, files) = site(shell, edits, Default::default());
    let named = |url: &Value| -> BTreeSet<String> {
        let path = &url.as_str().unwrap()[1..];
        let script = std::str::from_utf8(&files[Path::new(path)]).unwrap();
        let named = script.split("\"count_").skip(1);
        let named: BTreeSet<_> = named
            .map(|rest| rest.split('"').next().unwrap().to_owned())
            .collect();
        assert_eq!(script.matches(FILTER).count(), named.len(), "{path}");
        named
    };
    let views = regions["templates"].as_object().unwrap().iter();
    let views = views
        .filter(|(route, _)| *route != "home")
        .map(|(route, url)| (route.clone(), named(url)));
    (named(&regions["continuation"]), views.collect())
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_count_that_one_view_reads_travels_with_the_view() {
    for shell in [true, false] {
        let (first, views) = counts(shell, &[]);
        assert_eq!(first, set(&[]));
        assert_eq!(views.len(), 7);
        for (i, named) in (1..).zip(views.values()) {
            let own = [1, 2, 3].map(|panel| format!("r{i}p{panel}"));
            assert_eq!(*named, own.into(), "page{i}");
        }
    }
}

#[test]
fn documents_without_a_separate_view_keep_one_statement() {
    let work = PublicationWork {
        keep_data_views: true,
        ..Default::default()
    };
    let (_, files) = site(false, &[], work);
    let scripts = files.iter().filter(|(path, _)| path.starts_with("regions"));
    let tables = scripts.map(|(_, script)| {
        let script = std::str::from_utf8(script).unwrap();
        let counts = script.matches("\"count_").count();
        (counts, script.matches("var [d").count())
    });
    let tables: Vec<_> = tables.filter(|table| *table != (0, 0)).collect();
    // The routes have one module, since nothing in it differs.
    assert_eq!(tables, [(21, 1)]);
}

#[test]
fn a_count_that_something_else_reads_stays_in_the_first_script() {
    let bump = "  action bump:";
    let action = format!("  state noted = 0\n  action note:\n    noted = count_r1p1\n{bump}");
    let page = "      if page == \"home\":";
    let button = format!("      button `Noted ${{noted}}` press=note\n{page}");
    let third = "          text `Page 3 panel 1:";
    let other = format!("          text `Also ${{count_r2p1}}`\n{third}");
    let (first, views) = counts(true, &[(bump, &action), (page, &button), (third, &other)]);
    assert_eq!(first, set(&["r1p1", "r2p1"]));
    assert_eq!(views["page1"], set(&["r1p2", "r1p3"]));
    assert_eq!(views["page2"], set(&["r2p2", "r2p3"]));
    assert_eq!(views["page3"], set(&["r3p1", "r3p2", "r3p3"]));
}

/// Every turn checks that the products are finite, so they stay, and with them the counts that
/// they read by number.
#[test]
fn a_count_that_a_kept_derive_reads_by_number_stays_with_it() {
    let bump = "  action bump:";
    let mut derives = String::new();
    let mut read = String::new();
    let ids: Vec<_> = (1..8)
        .flat_map(|page| [1, 2].map(|panel| format!("r{page}p{panel}")))
        .collect();
    for id in &ids {
        derives.push_str(&format!("  derive twice_{id} = count_{id} * 2\n"));
        read.push_str(&format!("${{twice_{id}}} "));
    }
    derives.push_str(bump);
    let text = "        text \"Home\"";
    let (first, views) = counts(
        true,
        &[(bump, &derives), (text, &format!("        text `{read}`"))],
    );
    assert_eq!(first, ids.into_iter().collect());
    for (i, named) in (1..).zip(views.values()) {
        assert_eq!(*named, BTreeSet::from([format!("r{i}p3")]), "page{i}");
    }
}

/// `data_arms::split` sees only the shared script. The entries stay together when a document keeps
/// a factory, a reader by number or a function that a row names.
#[test]
fn entries_stay_together_when_a_document_keeps_what_they_need() {
    let module = |filter: &str, factory: &str, own: &str| {
        format!(
            "export default function(r){{const $D={{}};function $dt0_1(f,r){{const o=[];for(let i=0;i<r.length;i+=2){{const x0=r[i],x1=r[i+1];o.push($D[x0]=k=>f(x0,k,x1));}}return o;}}function d1(k){{return {filter}}}function $df0($id,k,$c0){{return {factory}}}var [d2,d3]=$dt0_1($df0,[2,d1,3,d1]);function $df1($id,k,$c0){{return $D[$c0](k)}}{own}r(d2,d3,$df1);}}"
        )
    };
    let library = |second: String| {
        let modules = BTreeMap::from([("a", module("k", "$c0(k)", "")), ("b", second)]);
        let shared = super::super::super::data_library::share(&modules, &[], true, None);
        shared.unwrap().unwrap().0
    };
    let apart = library(module("k", "$c0(k)", ""));
    assert!(apart.contains("var [d2]=$dt0_1($df0,[2,d1]);var [d3]=$dt0_1($df0,[3,d1]);"));
    for (what, second) in [
        ("factory", module("k", "$c0(k)+1", "")),
        (
            "reader",
            module("k", "$c0(k)", "function d4(k){return $df1(4,k,2)}"),
        ),
        (
            "own factory",
            module("k", "$c0(k)", "function $df2($id,k,$c0){return $D[$c0](k)}"),
        ),
        ("row", module("k+1", "$c0(k)", "")),
    ] {
        let kept = library(second);
        assert!(
            kept.contains("function $dt0_1") && !kept.contains("var ["),
            "{what}: {kept}"
        );
    }
}

use super::recorded::byte_failures;
use super::{generate, json, recorded, routes, Value};
fn limits(record: &str) -> Vec<Value> {
    serde_json::from_value(recorded::json(record)).unwrap()
}
pub fn observations() -> Vec<Value> {
    let (results, growth) = observe(limits);
    assert!(growth.is_empty(), "{}", growth.join("\n"));
    results
}
/// What each subject publishes, and every file of any of them that is over its limit.
fn observe(limits: impl Fn(&str) -> Vec<Value>) -> (Vec<Value>, Vec<String>) {
    let mut growth = vec![];
    let results = [generate::NOTES, generate::FIXTURE, generate::GATES].into_iter().map(|subject| {
        let dir = tempfile::tempdir().unwrap();
        let r = exact_static_web::build(&exact_static_web::Build {
            app: generate::root().join(subject), out: dir.path().join("site"),
            development: false, fragment: None,
        });
        let record = match subject {
            generate::NOTES => Some("notes-bytes"),
            generate::FIXTURE => Some("routes-bytes"),
            _ => None,
        };
        if let Some(record) = record.filter(|_| r.exit_code == 0) {
            let files = without_digests(&dir.path().join("site"), &r.result);
            let over = byte_failures(&files, &limits(record));
            growth.extend(over.iter().map(|row| format!("{subject} {row}")));
        }
        if subject == generate::FIXTURE && r.exit_code == 0 {
            let probes: Vec<Value> = serde_json::from_value(recorded::json("routes-awaited")).unwrap();
            let mut findings=vec![];
            for probe in probes.iter().find(|p|p["check"]==format!("routes-behaviour/{subject}")).unwrap()["awaits"].as_array().unwrap() {
                let op=probe["op"].as_str().unwrap();
                let p=routes::trace(&generate::case("awaited",subject,"/items/a",json!([{"op":op}]),&[]));
                if p["unavailable"] == format!("unimplemented product operation {op}") {
                    findings.push(json!({"id":"web.routes-awaited","message":if op=="click" {"link awaits an engine navigation input".to_owned()} else {format!("page lifecycle {op} awaits comparison")}}));
                } else { assert!(p["unavailable"].is_null(),"unexpected reference failure: {}",p["unavailable"]); }
            }
            json!({"check":format!("routes-behaviour/{subject}"),"exit":i32::from(!findings.is_empty()),"findings":findings})
        } else {
            json!({"check":format!("routes-publication/{subject}"),"exit":r.exit_code,"findings":r.findings})
        }
    }).collect();
    (results, growth)
}
pub fn module_name(file: &str) -> Option<&str> {
    file.strip_prefix("regions/")?.strip_suffix(".js")
}
pub fn with_fixed_names(text: String, modules: &[&str]) -> String {
    let fixed = |text: String, name: &&str| text.replace(name, &"module".repeat(8)[..name.len()]);
    modules.iter().fold(text, fixed)
}
/// Writes the same letters for the name of each module, and zeros for the plan digest in the key of
/// saved replies. Both are digests, whose letters alone move the Brotli size of a page. Every change
/// of the shared runtime renames the modules, so each is listed by the route it draws, and the one
/// they share as `continuation`.
fn without_digests(site: &std::path::Path, publication: &Value) -> Vec<Value> {
    let files = publication["files"].as_array().unwrap().iter();
    let files = files.map(|row| row["file"].as_str().unwrap());
    let regions = &publication["regions"];
    let mut roles: Vec<_> = regions["templates"].as_object().unwrap().iter().collect();
    let shared = "continuation".to_owned();
    roles.push((&shared, &regions[&shared]));
    let modules: Vec<_> = files.clone().filter_map(module_name).collect();
    let key = "KEPT_PRE='exact:kept:v1:";
    files
        .map(|file| {
            let mut text = std::fs::read_to_string(site.join(file)).unwrap();
            text = with_fixed_names(text, &modules);
            if let Some(at) = text.find(key).map(|at| at + key.len()) {
                text.replace_range(at..at + 12, "000000000000");
            }
            let named = |(_, path): &&(&String, &Value)| path.as_str().unwrap()[1..] == *file;
            let name = roles.iter().find(named);
            let name = name.map_or(file.to_owned(), |(role, _)| format!("regions/{role}.js"));
            json!({"file":name,"raw":text.len(),"brotli":super::script_brotli(&text)})
        })
        .collect()
}
pub fn validate(rows: &[Value], results: &[Value]) -> Vec<String> {
    let mut failures = vec![];
    for r in results {
        let matches: Vec<_> = rows.iter().filter(|w| w["check"] == r["check"]).collect();
        let ds = r["findings"].as_array().unwrap();
        if matches.is_empty() {
            if r["exit"] != 0 {
                failures.push(format!("{}: unlisted refusal {ds:?}", r["check"]));
            }
        } else if matches[0]["awaits"].is_array() {
            let expected = matches[0]["awaits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| json!({"id":"web.routes-awaited","message":p["reason"]}))
                .collect::<Vec<_>>();
            if matches.len() != 1 || ds != &expected {
                failures.push(format!(
                    "{}: awaited dimension changed or passed: {ds:?}",
                    r["check"]
                ));
            }
        } else if matches.len() != 1
            || r["exit"] == 0
            || ds.len() != 1
            || ds[0]["id"] != matches[0]["id"]
            || ds[0]["message"] != matches[0]["reason"]
        {
            failures.push(format!(
                "{}: awaited refusal changed or passed: {ds:?}",
                r["check"]
            ));
        }
    }
    for w in rows {
        if !results.iter().any(|r| r["check"] == w["check"]) {
            failures.push(format!("{}: stale awaited check", w["check"]));
        }
    }
    failures
}
#[test]
fn seeded_routes_awaited_stale_missing_and_wrong_reason() {
    let rows: Vec<Value> = serde_json::from_value(recorded::json("routes-awaited")).unwrap();
    let (results, growth) = observe(|record| {
        let mut limits = limits(record);
        limits[0]["raw"] = json!(0);
        limits
    });
    for subject in [generate::NOTES, generate::FIXTURE] {
        assert!(growth.iter().any(|row| row.starts_with(subject)));
    }
    assert!(validate(&rows, &results).is_empty());
    for seed in [
        "partial passing",
        "stale",
        "missing",
        "wrong reason",
        "passing",
    ] {
        let mut mutant = rows.clone();
        let mut actual = results.clone();
        match seed {
            "partial passing" => {
                actual[1]["findings"].as_array_mut().unwrap().remove(0);
            }
            "stale" => mutant.push(
                json!({"check":"removed-check","id":"web.static-required","reason":"removed"}),
            ),
            "missing" => {
                mutant.remove(0);
            }
            "wrong reason" => mutant[0]["awaits"][0]["reason"] = json!("another refusal"),
            _ => {
                actual[1]["exit"] = json!(0);
                actual[1]["findings"] = json!([]);
            }
        }
        assert!(!validate(&mutant, &actual).is_empty(), "{seed}");
        println!("awaited seed refused: {seed}");
    }
}
#[test]
fn seeded_routes_growth_shows_without_the_digests() {
    let site = tempfile::tempdir().unwrap();
    std::fs::create_dir(site.path().join("regions")).unwrap();
    let measure = |[page, shared]: [&str; 2], digest: &str, more: &str| {
        let [page, shared] = [page, shared].map(|module| format!("regions/{module}.js"));
        let kept = format!("const KEPT_PRE='exact:kept:v1:{digest}:';");
        for (file, text) in [
            (&page, more),
            (&shared, &kept),
            (&"index.html".to_owned(), &page),
        ] {
            std::fs::write(site.path().join(file), text).unwrap();
        }
        let publication = json!({
            "files":[{"file":page},{"file":shared},{"file":"index.html"}],
            "regions":{"templates":{"note":format!("/{page}")},"continuation":format!("/{shared}")}
        });
        without_digests(site.path(), &publication)
    };
    let limits = measure(["Qx7", "wP4"], "0123456789ab", "");
    assert_eq!(measure(["fJ2", "aZ9"], "ba9876543210", ""), limits);
    // The route's module stays smaller than the shared one.
    let grown = measure(["fJ2", "aZ9"], "ba9876543210", ";");
    assert_eq!(byte_failures(&grown, &limits).len(), 2);
}
#[test]
fn seeded_routes_document_byte_growth_is_refused() {
    for name in ["routes-bytes", "notes-bytes"] {
        let limits = limits(name);
        assert!(byte_failures(&limits, &limits).is_empty());
        let mut shrink = limits.clone();
        shrink[0]["raw"] = json!(0);
        assert!(byte_failures(&shrink, &limits).is_empty());
        for i in 0..limits.len() {
            let mut files = limits.clone();
            for k in ["raw", "brotli"] {
                files[i][k] = json!(files[i][k].as_u64().unwrap() + 1);
            }
            assert_eq!(byte_failures(&files, &limits).len(), 2);
        }
    }
}

//! The compiler stops before publishing anything from an over-budget expansion.
use super::diagnostics::{diagnostics, App};
use serde_json::json;
use std::{fs, process::Command};

const SOURCE: &str = r#"component App:
  view:
    column:
      Line()
      Line()
component Line:
  view:
    text "ok"
"#;

#[test]
fn expansion_budget_counts_the_crossing_site_and_preserves_the_plan() {
    let app = App::new();
    app.write("app.contract", SOURCE);
    let args = ["app.contract", "--json", "-o", "out.plan", "--map"];
    assert!(diagnostics(&app.run(&args), 0).is_empty());
    let plan = app.0.join("out.plan");
    let original = fs::read(&plan).unwrap();
    let map = app.0.join("out.plan.map.json");
    let previous = fs::read(&map).unwrap();
    app.write("app.contract", &SOURCE.replace("ok", "edited"));
    let build = |n| app.run(&[&args[..], &["--max-sites", n]].concat());
    let errors = diagnostics(&build("2"), 1);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["id"], "compile-budget");
    assert_eq!(
        errors[0]["budget"],
        json!({
            "phase":"expand", "pass":0, "metric":"sites", "unit":"sites",
            "observed":3, "limit":2, "components":[{"name":"Line","sites":2}]
        })
    );
    assert_eq!(fs::read(&plan).unwrap(), original);
    assert_eq!(fs::read(&map).unwrap(), previous);
    assert!(diagnostics(&build("3"), 0).is_empty());
    assert_ne!(fs::read(&plan).unwrap(), original);
}

#[test]
fn check_inherits_each_project_limit_unless_overridden() {
    let app = App::new();
    app.write("app.contract", SOURCE);
    app.write("app.json", r#"{"app":{"id":"dev.example.budget","name":"Budget"},"compiler":{"maxSites":2,"maxMemory":"1B"}}"#);
    let check = |extra: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_contract"))
            .current_dir(&app.0)
            .args(["check", "app.contract", "--json"])
            .args(extra)
            .env("EXACT_COMPILER_MAX_SITES", "100")
            .env("EXACT_COMPILER_MAX_MEMORY", "invalid")
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.success(), report["ok"]);
        report["diagnostics"].as_array().unwrap().clone()
    };
    let errors = check(&["--max-memory", "64GiB"]);
    assert_eq!(errors[0]["budget"]["unit"], "sites");
    let errors = check(&["--max-sites", "3"]);
    let budget = &errors[0]["budget"];
    assert_eq!(budget["unit"], "bytes");
    assert_eq!(budget["limit"], 1);
    assert!(budget["observed"].as_u64().unwrap() > 1);
    let metric = if cfg!(target_os = "macos") {
        "physical footprint"
    } else if cfg!(windows) {
        "private bytes"
    } else {
        "resident memory"
    };
    assert_eq!(budget["metric"], metric);
    assert!(errors[0]["message"].as_str().unwrap().contains(metric));
    assert!(check(&["--max-sites", "3", "--max-memory", "64GiB"]).is_empty());
    for (key, value) in [
        ("maxMemory", json!("1TB")),
        ("maxSites", json!(2.0)),
        ("maxSites", json!(-1.5)),
        ("maxSites", json!(0)),
    ] {
        let manifest =
            json!({"app":{"id":"dev.example.budget","name":"Budget"},"compiler":{(key):value}});
        app.write("app.json", &manifest.to_string());
        let errors = check(&[]);
        let message = errors[0]["message"].as_str().unwrap();
        assert_eq!(message.matches(key).count(), 1, "{value}: {message}");
    }
}

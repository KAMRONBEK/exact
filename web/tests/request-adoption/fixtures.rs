//! Request fixtures with translations and browser commands.
use serde_json::json;
use std::{fs, path::Path};

/// Both views must repay the transactional loader.
pub(super) fn linked() -> String {
    let prices = "        text item.price.toString()\n".repeat(50);
    super::split()
        .replace(
            r#"        text "Offer 0""#,
            r#"        text t("label") testId="label""#,
        )
        .replace(
            "        text item.name",
            &format!("{prices}        text item.name"),
        )
}

pub(super) fn translate(app: &Path, source: &str) -> String {
    let strings = app.join("strings");
    fs::create_dir(&strings).unwrap();
    for (tag, label) in [("en", "English label"), ("de", "Deutscher Text")] {
        fs::write(
            strings.join(format!("{tag}.json")),
            json!({"label":label}).to_string(),
        )
        .unwrap();
    }
    source
        .replace(
            "  action follow",
            "  action choose(tag: string):\n    setLocale(tag)\n  action follow",
        )
        .replace(
            "        text item.name testId=",
            r#"        text t("label") testId="label"
        button "English" press=choose("en")
        button "Deutsch" press=choose("de")
        text item.name testId="#,
        )
}

pub(super) fn commands(app: &Path, manifest: &mut serde_json::Value) {
    manifest["web_live_markdown"] = json!(true);
    manifest["modules"] = json!(["app-sources"]);
    manifest["grants"] = json!(["clipboard.write"]);
    let module = include_str!("commands.ts");
    fs::write(app.join("app.ts"), module).unwrap();
    fs::create_dir(app.join("assets")).unwrap();
    let wav = include_bytes!("../../../semantics/corpus/actions/assets/tick.wav");
    fs::write(app.join("assets/tick.wav"), wav).unwrap();
    fs::create_dir(app.join("strings")).unwrap();
    fs::write(app.join("strings/en.json"), r#"{"greeting":"Hello"}"#).unwrap();
    fs::write(app.join("strings/de.json"), r#"{"greeting":"Hallo"}"#).unwrap();
}

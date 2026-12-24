//! Publications for typed-fields-browser.test.mjs: fields whose app ignores an unfinished value
//! or corrects a finished one.
use exact_static_web::{build, Build};
use std::{fs, path::Path};

const FIELDS: &str = include_str!("fixtures/typed-fields.contract");
const NUMBER: &str = r#"component App:
  state count = 7
  action setCount(value: string):
    count = parseNumber(value) ?? 7
  view:
    column:
      input type="number" value=count.toString() input=setCount aria-label="Count"
      text `${count}` role="status"
"#;

fn publish(name: &str, source: &str, development: bool) -> String {
    let temp = tempfile::tempdir().unwrap();
    let app = include_str!("../../apps/hello/app.json");
    fs::write(temp.path().join("app.json"), app).unwrap();
    fs::write(temp.path().join("app.contract"), source).unwrap();
    let out = temp.path().join("site");
    let result = build(&Build {
        app: temp.path().into(),
        out: out.clone(),
        development,
        fragment: None,
    });
    assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
    let html = fs::read_to_string(out.join("index.html")).unwrap();
    if let Some(dest) = std::env::var_os("EXACT_TYPED_FIELDS") {
        fs::write(Path::new(&dest).join(format!("{name}.html")), &html).unwrap();
    }
    html
}

#[test]
fn only_a_page_with_a_typed_field_carries_its_guard() {
    let routed = FIELDS.replace("component App:", "component Form:");
    let routed = format!(
        "routes nav:\n  form \"/\" render=build Form\n\ncomponent App:\n  view:\n    main:\n      outlet\n\n{routed}"
    );
    for (name, source) in [("fields", FIELDS), ("routed", &routed), ("number", NUMBER)] {
        for (mode, development) in [("release", false), ("development", true)] {
            let html = publish(&format!("{name}-{mode}"), source, development);
            assert!(html.contains("controlTyping("), "{name}-{mode}");
        }
    }
    let text = NUMBER.replace("type=\"number\"", "type=\"text\"");
    assert!(!publish("text", &text, false).contains("controlTyping("));
}

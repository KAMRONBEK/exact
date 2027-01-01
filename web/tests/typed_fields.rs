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

const SHARED: &str = r#"component App:
  state email = ""
  state phone = ""
  state url = ""
  state name = ""
  state count = 7
  action setPhone(value: string):
    phone = value
  action setUrl(value: string):
    url = value
  action setName(value: string):
    name = value
  action edit(value: string):
    email = value
  action setCount(value: string):
    count = parseNumber(value) ?? 7
  view:
    column:
      Field(kind="email", value=email, input=edit, label="Email")
      Field(kind="tel", value=phone, input=setPhone, label="Phone")
      Field(kind="url", value=url, input=setUrl, label="Site")
      Field(kind="number", value=count.toString(), input=setCount, label="Count")
      Field(kind="text", value=name, input=setName, label="Name")
      text `${email} ${phone} ${url} ${name} ${count}` role="status"

component Field(kind: string, value: string, input: action(string), label: string):
  view:
    column:
      input
        type=(kind == "email" ? "email" : kind == "tel" ? "tel" : kind == "url" ? "url" : kind == "number" ? "number" : "text")
        value=value
        input=input
        aria-label=label
"#;

#[test]
fn each_call_can_fix_its_own_input_type() {
    let text = SHARED.replace("kind=\"number\"", "kind=\"text\"");
    for (mode, development) in [("release", false), ("development", true)] {
        let html = publish(&format!("shared-{mode}"), SHARED, development);
        assert!(html.contains("controlTyping("));
        let html = publish(&format!("plain-{mode}"), &text, development);
        assert!(!html.contains("controlTyping("));
    }

    let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello/app.contract");
    let changing = SHARED.replace("kind=\"email\"", "kind=email");
    let findings = exact_static_web::check_source(&entry, &changing);
    assert!(
        findings
            .iter()
            .any(|d| d.id == "web.input-invalid" && d.message.contains("text or password")),
        "{findings:?}"
    );
}

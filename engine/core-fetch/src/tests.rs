use super::*;

#[test]
fn a_host_without_a_serving_origin_explains_the_missing_grant() {
    let source = r#"source load() -> string:
  url "/api/text"
  origin serving
component App:
  resource answer = load() as shape string
  view:
    text answer
"#;
    let plan = contract::compile(source).unwrap();
    let error = request(&plan, &plan.fetches[0], &[], None).err().unwrap();
    assert_eq!(
        error.message(),
        Some(format!("load: {}", Plan::MISSING_SERVING_ORIGIN).as_str())
    );
}

#[test]
fn a_parameter_only_a_header_names_stays_out_of_the_json_body() {
    let source = |lines: &str| {
        format!(
            r#"type Item = {{ id: string }}
source load(id: string, token: string) -> Item:
{lines}
component App:
  resource item = load("a", "t0k") as shape Item
  view:
    text item.id
"#
        )
    };
    let args = [Value::str("a"), Value::str("t0k")];
    let sent = |lines: &str| {
        let plan = contract::compile(&source(lines)).unwrap();
        let sent = request(&plan, &plan.fetches[0], &args, None).unwrap();
        let auth = sent.headers.iter().any(|(_, value)| value == "Bearer t0k");
        (String::from_utf8(sent.body).unwrap(), auth)
    };
    let auth = "  header \"Authorization\" \"Bearer {token}\"\n";
    let json = "  url \"https://a.test/\"\n  method \"POST\"\n  body json\n";
    assert_eq!(
        sent(&format!("{json}{auth}")),
        (r#"{"id":"a"}"#.into(), true)
    );
    let both = r#"{"id":"a","token":"t0k"}"#;
    assert_eq!(sent(json), (both.into(), false));
    let in_url = json.replace("a.test/", "a.test/{token}");
    assert_eq!(sent(&format!("{in_url}{auth}")), (both.into(), true));
}

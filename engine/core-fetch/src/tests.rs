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
    let error = (FETCHES.request)(&plan, &plan.fetches[0], &[], None)
        .err()
        .unwrap();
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
        let sent = (FETCHES.request)(&plan, &plan.fetches[0], &args, None).unwrap();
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

#[test]
fn fixed_reader_request_guard() {
    let plan = contract::compile(
        r#"source load() -> number:
  url "https://a.test/"
  method "POST"
  body json
component App:
  resource answer = load() as shape number
  view:
    text `${answer}`
"#,
    )
    .unwrap();
    let result = (FETCHES.request)(&plan, &plan.fetches[0], &[], None);
    if exact_core_data::REQUEST_BODIES {
        assert_eq!(result.unwrap().body, b"{}");
    } else {
        assert_eq!(
            result.err().unwrap().message(),
            Some("fetches.body-unlinked")
        );
    }
}

/// LLP 1016.005 D6.
#[test]
fn a_marked_list_leaves_out_the_items_that_do_not_match() {
    let table: Json =
        serde_json::from_str(include_str!("../../../plan/tests/skipped_lists.json")).unwrap();
    let plan = contract::compile(table["contract"].as_str().unwrap()).unwrap();
    let budget = (1 << 20, 1 << 20);
    for case in table["cases"].as_array().unwrap() {
        let row = plan.fetch_named(case["source"].as_str().unwrap()).unwrap();
        let ty = plan.source(row.source).ty;
        let read = |body: &str| reply(&plan, row, ty, body.as_bytes(), None);
        let answer = case["answer"].as_str().unwrap();
        let kept = case["kept"].as_str().map(|kept| read(kept).unwrap());
        assert_eq!(read(answer), kept, "{}", case["name"]);
        // The warnings of the second pass. An answer that fails has none.
        let shape = Shape::answer(&plan, plan.source(row.source)).unwrap();
        let mended = exact_js_value::skipped::mend(answer, &[], &shape);
        assert_eq!(mended.is_some(), kept.is_some(), "{}", case["name"]);
        let said = shape.take_skipped();
        let warnings = case["warnings"].as_array().unwrap();
        if kept.is_some() {
            assert_eq!(said.len(), warnings.len(), "{}: {said:?}", case["name"]);
        }
        for (line, warning) in said.iter().zip(warnings) {
            let start = format!(
                "{} left out {} of {} items. The first was item {}: ",
                warning["list"].as_str().unwrap(),
                warning["left_out"],
                warning["of"],
                warning["first"]
            );
            assert!(line.starts_with(&start), "{}: {line}", case["name"]);
        }
        let page = page::<true>(&plan, row, ty, answer.as_bytes(), budget);
        assert_eq!(page.ok(), kept, "a page: {}", case["name"]);
        let project = exact_js_value::declared::project(&plan, row, ty, answer.as_bytes());
        assert_eq!(project.ok(), kept, "the tools: {}", case["name"]);
        // The rows of an earlier answer that did not change are the same values.
        let good = table["cases"][0]["answer"].as_str().unwrap();
        if let Some(held) = read(good).filter(|_| case["source"] == "page") {
            let after = reply(&plan, row, ty, answer.as_bytes(), Some(&held));
            assert_eq!(after, kept, "after a good answer: {}", case["name"]);
        }
        // A collection stores what the server has, so its rows are read strictly.
        let strict = decode_bound(&plan, row, ty, answer.as_bytes()).0.is_some();
        assert_eq!(
            strict,
            case["warnings"].as_array().unwrap().is_empty() && !case["kept"].is_null(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn an_argument_can_name_the_server() {
    let plan = contract::compile(
        r#"type Item = { id: string }
api account:
  url "{server}/v1"
  source add(server: string, id: string) -> Item:
    post "/items/{id}"
    body json
component App:
  mutation added as shape Item
  action save:
    send added = account.add("https://one.example", "a")
  view:
    button "Save" press=save
"#,
    )
    .unwrap();
    let row = &plan.fetches[0];
    assert_eq!(plan.str(row.origin), "https:");
    let request = with_servers(FETCHES).request;
    let args = [Value::str("https://one.example"), Value::Unit];
    for args in [&args[..1], &args[..]] {
        let error = request(&plan, row, args, None).err().unwrap();
        assert!(error
            .message()
            .unwrap()
            .contains("an argument its URL names is not text"));
    }
    let sent = |server: &str| request(&plan, row, &[Value::str(server), Value::str("a b")], None);
    let table: Json =
        serde_json::from_str(include_str!("../../../plan/tests/server_addresses.json")).unwrap();
    for (address, server) in table["good"].as_object().unwrap() {
        let sent = sent(address).ok().unwrap();
        let server = server.as_str().unwrap();
        assert_eq!(sent.url, format!("{server}/v1/items/a%20b"));
        assert_eq!(sent.body, br#"{"id":"a b"}"#);
    }
    for address in table["bad"].as_array().unwrap() {
        let error = sent(address.as_str().unwrap()).err();
        let error = error.unwrap_or_else(|| panic!("{address} is sent"));
        let why = error.message().unwrap_or_default().to_owned();
        assert!(why.ends_with(&exact_plan::not_a_server("server")), "{why}");
    }
}
